//! Журнал пользовательских данных на `yrs` (C2, ADR 0006 и 0007).
//!
//! [`Journal`] — документ CRDT в памяти и его файлы на диске. Операция
//! ([`Op`]) ложится в документ одной транзакцией (`doc.rs`), обновление этой
//! транзакции — кадром в хвост файла (`store.rs`). Проекция в базу — C3
//! (`apply.rs`, `rebuild.rs`, `projection.rs`).

mod apply;
mod codec;
mod doc;
pub mod inspect;
#[cfg(test)]
mod inspect_history_tests;
#[cfg(test)]
mod inspect_tests;
pub mod op;
pub mod op_meta;
mod passport;
mod projection;
#[cfg(test)]
mod r1_6b_tests;
mod rebuild;
mod relink;
mod stale;
mod start_over;
mod store;

use std::any::Any;
use std::collections::{BTreeSet, HashMap};
use std::panic::AssertUnwindSafe;
use std::path::Path;

use plinth_library::db::JournalMark;
use plinth_library::model::TrackPassport;
use plinth_types::{CoreError, DeviceId, Timestamp, TrackId};
use yrs::updates::decoder::Decode;
use yrs::updates::encoder::Encode;
use yrs::{Doc, ReadTxn, StateVector, Transact, TransactionMut, Update};

pub use doc::JournalState;
use doc::Roots;
pub use op::Op;
pub use op_meta::{OP_SCHEMA, OpMeta};
pub use passport::{describe_changed, describe_missing};
pub use projection::{CatchUp, catch_up, record_and_project, record_and_project_all};
pub use rebuild::rebuild;
pub use relink::relink;
pub(crate) use stale::{absorb_passports, absorbable_passports, contained_in};
pub use start_over::{damaged_snapshot, start_over};
use store::Store;

/// Сколько операций журнала ложится одной правкой, когда их тысячи (Р9д). Время правки растёт от числа
/// прослушиваний и решений о склейке в ней квадратом (`Roots::write_all`, массивы `yrs`): 12 000
/// прослушиваний одной правкой — 5,3 с (debug), пачками по 500 — 0,23 с; 24 000 в `start_over` одной
/// транзакцией — 22 с, пачками — 0,45 с. Кто пишет их тысячами (`start_over`, слияние в `relink`, будущий
/// импорт истории), режет по этой константе: пачка за пачкой, а не всё сразу.
pub const WRITE_CHUNK: usize = 500;

pub struct Journal {
    doc: Doc,
    roots: Roots,
    store: Store,
    device: DeviceId,
}

impl Journal {
    /// Открывает журнал в каталоге `dir`, создавая новый, если его там нет.
    /// `device` — эта установка приложения, автор новых операций.
    ///
    /// Идентификатор клиента `yrs` новый на каждое открытие, как в Yjs: так
    /// две реплики не получат один идентификатор, даже если журнал
    /// восстановлен из копии на другом телефоне. Постоянный автор — в
    /// метаданных операции.
    ///
    /// Снимок, который не читается, — ошибка (`Storage`), файлы не тронуты;
    /// паникой её не заменить: на мусоре с верной суммой `yrs` паникует, и
    /// паника тоже ошибка («journal: unreadable snapshot: panicked: …»). Что
    /// с таким снимком делать, решает вызывающий: [`damaged_snapshot`],
    /// [`start_over`].
    ///
    /// Хвост читается так, как сказано в `store.rs`: порча и несошедшийся
    /// заголовок откладывают файл рядом, а годные кадры применяются. Кадр,
    /// который `yrs` не разбирает или применяет паникой, пропускается (после
    /// паники документ собирается заново без него) и тоже откладывается. Ремонт
    /// — свёртка в снимок — не требует места, чтобы просто открыться: не вышел —
    /// `warn`, и первая же правка положит всё снимком.
    pub fn open(dir: &Path, device: DeviceId) -> Result<Self, CoreError> {
        let (store, loaded) = Store::open(dir)?;
        let frames: Vec<&[u8]> = loaded.frames.iter().chain(&loaded.salvaged).map(Vec::as_slice).collect();
        let (doc, roots, skipped) = load(&loaded.snapshot, &frames)?;
        let mut journal = Self { doc, roots, store, device };
        if skipped > 0 {
            // Кадр, который не обновление, не пропадает без следа: свёртка ниже унесла бы его.
            journal.store.keep_tail_aside("damaged");
        }
        if loaded.repair || skipped > 0 {
            // Свёртка нужна месту: не вышла — не отказ открытия. Журнал помнит, что на диске
            // не всё, и первая же правка положит всё снимком.
            if let Err(error) = journal.compact() {
                log::warn!("journal: the repair is not saved yet, the next write retries: {error}");
            }
        }
        Ok(journal)
    }

    pub fn device(&self) -> DeviceId {
        self.device
    }

    /// Какое состояние журнала сейчас: меняется с каждой правкой.
    pub fn mark(&self) -> JournalMark {
        JournalMark { journal: self.store.journal_id(), seq: i64::try_from(self.store.seq()).unwrap_or(i64::MAX) }
    }

    /// Записывает операцию; `None` — она ничего не меняет, и журнал не
    /// тронут. Ошибка записи на диск — правка осталась в памяти, следующая
    /// запишет её вместе с собой.
    pub fn record(&mut self, op: &Op) -> Result<Option<OpMeta>, CoreError> {
        self.record_at(op, Timestamp::now())
    }

    /// То же, что [`Journal::record`], но с заданным временем записи.
    pub fn record_at(&mut self, op: &Op, at: Timestamp) -> Result<Option<OpMeta>, CoreError> {
        self.record_all_at(std::slice::from_ref(op), at)
    }

    /// Записывает операции одной правкой: одна транзакция документа, один
    /// кадр на диске — импорт плейлиста в сотни строк не пишет сотни кадров.
    /// `None` — ни одна ничего не меняет.
    ///
    /// Всё или ничего: пакет ведёт себя как те же операции по одной (видят друг
    /// друга: плейлист, созданный в пакете, в нём же переименовывают). Применяются
    /// по одной все по порядку — применяется и пакет. Какая-то нет — ошибка
    /// этой операции (`Unavailable`), а документ, диск, метка ([`Journal::mark`]) и
    /// снимок ([`Journal::snapshot`]) остаются прежними.
    ///
    /// Время растёт квадратом от числа прослушиваний и решений о склейке в пачке;
    /// кто пишет их тысячами, режет по [`WRITE_CHUNK`]. Одна правка — один кадр на
    /// диске, поэтому режет вызывающий, а не `record_all`: он же решает, что
    /// пачка — «всё или ничего».
    pub fn record_all(&mut self, ops: &[Op]) -> Result<Option<OpMeta>, CoreError> {
        self.record_all_at(ops, Timestamp::now())
    }

    /// То же, что [`Journal::record_all`], но с заданным временем записи `at`.
    /// Время решает спор записей одного ключа регистра (`doc.rs`): побеждает
    /// большее, при равенстве — большая установка. Запись, видевшая значение
    /// ключа, получает время не меньше его времени + 1 мс, даже если `at`
    /// меньше: отстающие часы не дают старому значению победить новое. Возвращает
    /// заголовок правки с переданным `at`.
    pub fn record_all_at(&mut self, ops: &[Op], at: Timestamp) -> Result<Option<OpMeta>, CoreError> {
        let meta = OpMeta::new(self.device, at);
        let update = {
            let mut txn = self.doc.transact_mut();
            if self.roots.write_all(&mut txn, ops, &meta)? == 0 {
                return Ok(None);
            }
            txn.encode_update_v1()
        };
        let doc = &self.doc;
        self.store.persist(&update, || snapshot(doc))?;
        Ok(Some(meta))
    }

    pub fn state(&self) -> JournalState {
        self.roots.state(&self.doc.transact())
    }

    /// Установки, журнал которых начат заново из базы (Р9д, `start_over`): их копии в
    /// папке — прежние, и «Восстановить» данных из них не берёт.
    pub fn superseded(&self) -> BTreeSet<DeviceId> {
        self.roots.superseded(&self.doc.transact()).into_iter().collect()
    }

    /// Паспорт трека (C4); нет его — `None`.
    pub fn passport(&self, track: TrackId) -> Option<TrackPassport> {
        self.roots.passport(&self.doc.transact(), track)
    }

    /// Действующие паспорта треков `tracks` (C4): одним проходом по карте
    /// паспортов, победитель — по тому же правилу, что в [`Journal::state`].
    /// Трека без читаемого паспорта в ответе нет.
    pub(crate) fn passports_of(&self, tracks: &BTreeSet<TrackId>) -> HashMap<TrackId, TrackPassport> {
        self.roots.passports_of(&self.doc.transact(), tracks)
    }

    /// Что журнал уже знает — для обмена с другим журналом (C4, v1.5).
    pub fn state_vector(&self) -> Vec<u8> {
        self.doc.transact().state_vector().encode_v1()
    }

    /// Всё, чего не знает журнал с вектором `state_vector`, — update v1.
    pub fn updates_since(&self, state_vector: &[u8]) -> Result<Vec<u8>, CoreError> {
        let known = StateVector::decode_v1(state_vector).map_err(|e| unreadable("state vector", &e))?;
        Ok(self.doc.transact().encode_state_as_update_v1(&known))
    }

    /// Вливает `update` из [`Journal::updates_since`] другого журнала;
    /// `false` — ничего нового. Проекцию после слияния пересобирают.
    pub fn merge(&mut self, update: &[u8]) -> Result<bool, CoreError> {
        let changed = {
            let mut txn = self.doc.transact_mut();
            apply_v1(&mut txn, update)?;
            !(txn.insert_set().is_empty() && txn.delete_set().is_empty())
        };
        if changed {
            let doc = &self.doc;
            self.store.persist(update, || snapshot(doc))?;
        }
        Ok(changed)
    }

    /// Сворачивает хвост в снимок, не дожидаясь его длины.
    pub fn compact(&mut self) -> Result<(), CoreError> {
        let result = self.store.compact(&snapshot(&self.doc));
        if result.is_err() {
            // Документ мог уйти вперёд диска (паника посреди вызова): следующая правка положит всё снимком.
            self.store.mark_unsaved();
        }
        result
    }

    /// Всё состояние журнала — update v2, как в его файле `snapshot`. Из
    /// него копия в папке человека (C4).
    pub fn snapshot(&self) -> Vec<u8> {
        snapshot(&self.doc)
    }

    /// Вливает снимок [`Journal::snapshot`] другого журнала; `false` —
    /// ничего нового. Проекцию после слияния пересобирают.
    pub fn merge_snapshot(&mut self, snapshot: &[u8]) -> Result<bool, CoreError> {
        let update = Update::decode_v2(snapshot).map_err(|e| unreadable("snapshot", &e))?;
        self.merge(&update.encode_v1())
    }

    /// Есть ли в снимке то, чего журнал не знает: слияние его что-то
    /// изменило бы. Сам журнал не меняется — сливается его копия в памяти.
    pub fn news_in(&self, snapshot: &[u8]) -> Result<bool, CoreError> {
        let update = Update::decode_v2(snapshot).map_err(|e| unreadable("snapshot", &e))?;
        let copy = Doc::new();
        apply_v2(&mut copy.transact_mut(), &self.snapshot())?;
        let mut txn = copy.transact_mut();
        txn.apply_update(update).map_err(|e| unreadable("snapshot", &e))?;
        Ok(!(txn.insert_set().is_empty() && txn.delete_set().is_empty()))
    }
}

/// Что лежит в снимках `snapshots` вместе, без журнала на диске: осмотр
/// найденных копий (C4).
pub fn state_of(snapshots: &[&[u8]]) -> Result<JournalState, CoreError> {
    let doc = Doc::new();
    let roots = Roots::new(&doc);
    {
        let mut txn = doc.transact_mut();
        for snapshot in snapshots {
            apply_v2(&mut txn, snapshot)?;
        }
    }
    Ok(roots.state(&doc.transact()))
}

/// Байты — снимок журнала: `yrs` его разбирает.
pub(crate) fn check_snapshot(snapshot: &[u8]) -> Result<(), CoreError> {
    Update::decode_v2(snapshot).map(drop).map_err(|e| unreadable("snapshot", &e))
}

fn snapshot(doc: &Doc) -> Vec<u8> {
    doc.transact().encode_state_as_update_v2(&StateVector::default())
}

/// Разбирает снимок и применяет к `doc`; ошибка — причина текстом. Разбор —
/// до транзакции, а паника `yrs` на байтах, которые он не читает, — та же
/// ошибка: текст паники в причине, потому что хук паники ядра под `guard` её
/// не пишет в лог.
fn apply_snapshot(doc: &Doc, snapshot: &[u8]) -> Result<(), String> {
    let applied = std::panic::catch_unwind(AssertUnwindSafe(|| {
        let update = Update::decode_v2(snapshot).map_err(|e| e.to_string())?;
        doc.transact_mut().apply_update(update).map_err(|e| e.to_string())
    }));
    applied.unwrap_or_else(|payload| Err(format!("panicked: {}", panic_text(payload.as_ref()))))
}

/// Сколько кадров хвоста могут уронить `yrs` паникой, прежде чем хвост считается нечитаемым целиком.
const MAX_PANICKING_FRAMES: usize = 8;

/// Документ из снимка и кадров хвоста. Кадр, который `yrs` не разбирает или применяет
/// паникой, — не обновление: он пропускается, остальные читаются. Паника при применении
/// могла оставить документ наполовину собранным, поэтому он собирается заново без этого
/// кадра. Число — сколько кадров пропущено.
fn load(snapshot: &[u8], frames: &[&[u8]]) -> Result<(Doc, Roots, usize), CoreError> {
    let mut skipped: Vec<usize> = Vec::new();
    'rebuild: loop {
        let doc = Doc::new();
        let roots = Roots::new(&doc);
        if !snapshot.is_empty() {
            apply_snapshot(&doc, snapshot).map_err(|reason| unreadable("snapshot", &reason))?;
        }
        let mut rejected = 0;
        {
            let mut txn = doc.transact_mut();
            for (index, frame) in frames.iter().enumerate() {
                if skipped.contains(&index) {
                    continue;
                }
                // Сумма кадра сошлась, значит, байты те, что записаны: не разбирается —
                // ошибка кода, не диска. Кадр пропускается.
                match std::panic::catch_unwind(AssertUnwindSafe(|| apply_v1(&mut txn, frame))) {
                    Ok(Ok(())) => {}
                    Ok(Err(error)) => {
                        log::error!("journal: frame {index} is not an update: {error}");
                        rejected += 1;
                    }
                    Err(payload) => {
                        log::error!("journal: frame {index} made yrs panic: {}", panic_text(payload.as_ref()));
                        skipped.push(index);
                        if skipped.len() > MAX_PANICKING_FRAMES {
                            skipped = (0..frames.len()).collect();
                        }
                        continue 'rebuild;
                    }
                }
            }
        }
        return Ok((doc, roots, skipped.len() + rejected));
    }
}

fn panic_text(payload: &(dyn Any + Send)) -> &str {
    payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("unknown panic")
}

fn apply_v2(txn: &mut TransactionMut, snapshot: &[u8]) -> Result<(), CoreError> {
    let update = Update::decode_v2(snapshot).map_err(|e| unreadable("snapshot", &e))?;
    txn.apply_update(update).map_err(|e| unreadable("snapshot", &e))
}

fn apply_v1(txn: &mut TransactionMut, update: &[u8]) -> Result<(), CoreError> {
    let update = Update::decode_v1(update).map_err(|e| unreadable("update", &e))?;
    txn.apply_update(update).map_err(|e| unreadable("update", &e))
}

fn unreadable(what: &str, error: &impl std::fmt::Display) -> CoreError {
    CoreError::storage(format!("journal: unreadable {what}: {error}"))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use plinth_library::model::{Playlist, PlaylistKind};
    use plinth_types::{DeviceId, PlaylistId, Timestamp, TrackId};

    use super::{Journal, Op};

    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> Self {
            Self(std::env::temp_dir().join(format!("plinth-journal-{}", DeviceId::new())))
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn mix() -> Playlist {
        Playlist {
            id: PlaylistId::new(),
            name: "Mix".to_owned(),
            kind: PlaylistKind::Manual,
            created_at: Timestamp::now(),
        }
    }

    #[test]
    fn recorded_ops_survive_a_reopen() {
        let dir = Scratch::new();
        let device = DeviceId::new();
        let track = TrackId::new();
        let mut journal = Journal::open(&dir.0, device).unwrap();
        journal.record(&Op::Like { track }).unwrap();
        journal.record(&Op::CreatePlaylist(mix())).unwrap();
        let (state, mark) = (journal.state(), journal.mark());
        drop(journal);

        let journal = Journal::open(&dir.0, device).unwrap();

        assert_eq!(journal.state(), state);
        assert_eq!(journal.mark(), mark);
    }

    #[test]
    fn state_survives_compaction() {
        let dir = Scratch::new();
        let device = DeviceId::new();
        let mut journal = Journal::open(&dir.0, device).unwrap();
        journal.record(&Op::Like { track: TrackId::new() }).unwrap();
        journal.compact().unwrap();
        journal.record(&Op::Like { track: TrackId::new() }).unwrap();
        let (state, mark) = (journal.state(), journal.mark());
        drop(journal);

        let journal = Journal::open(&dir.0, device).unwrap();

        assert_eq!(journal.state(), state);
        assert_eq!(journal.state().likes.len(), 2);
        assert_eq!(journal.mark(), mark);
    }

    /// Метка сдвигается на единицу с каждой правкой, и только с правкой.
    #[test]
    fn mark_moves_with_every_change_only() {
        let dir = Scratch::new();
        let mut journal = Journal::open(&dir.0, DeviceId::new()).unwrap();
        let track = TrackId::new();
        let start = journal.mark();

        journal.record(&Op::Like { track }).unwrap();
        assert!(journal.record(&Op::Like { track }).unwrap().is_none());
        journal.record(&Op::Unlike { track }).unwrap();

        assert_eq!(journal.mark().journal, start.journal);
        assert_eq!(journal.mark().seq, start.seq + 2);
    }

    #[test]
    fn different_journals_have_different_ids() {
        let (a, b) = (Scratch::new(), Scratch::new());

        let first = Journal::open(&a.0, DeviceId::new()).unwrap().mark();
        let second = Journal::open(&b.0, DeviceId::new()).unwrap().mark();

        assert_ne!(first.journal, second.journal);
    }

    #[test]
    fn operations_carry_their_author() {
        let dir = Scratch::new();
        let device = DeviceId::new();
        let mut journal = Journal::open(&dir.0, device).unwrap();

        let meta = journal.record(&Op::Like { track: TrackId::new() }).unwrap().unwrap();

        assert_eq!(meta.device, device);
        assert_eq!(meta.schema, super::OP_SCHEMA);
    }

    /// Два устройства обменялись изменениями — у обоих одно и то же, и это
    /// переживает перезапуск.
    #[test]
    fn merged_journals_agree_and_keep_it() {
        let (a, b) = (Scratch::new(), Scratch::new());
        let (phone_device, tablet_device) = (DeviceId::new(), DeviceId::new());
        let mut phone = Journal::open(&a.0, phone_device).unwrap();
        let mut tablet = Journal::open(&b.0, tablet_device).unwrap();
        phone.record(&Op::Like { track: TrackId::new() }).unwrap();
        tablet.record(&Op::CreatePlaylist(mix())).unwrap();

        let to_tablet = phone.updates_since(&tablet.state_vector()).unwrap();
        let to_phone = tablet.updates_since(&phone.state_vector()).unwrap();
        assert!(tablet.merge(&to_tablet).unwrap());
        assert!(phone.merge(&to_phone).unwrap());
        assert!(!phone.merge(&to_phone).unwrap());

        assert_eq!(phone.state(), tablet.state());
        let state = phone.state();
        drop(phone);
        assert_eq!(Journal::open(&a.0, phone_device).unwrap().state(), state);
    }

    /// Порча кадра в хвосте: читается всё до неё, и это сразу ложится снимком.
    #[test]
    fn a_damaged_tail_is_repaired_on_open() {
        let dir = Scratch::new();
        let device = DeviceId::new();
        let (kept, lost) = (TrackId::new(), TrackId::new());
        let mut journal = Journal::open(&dir.0, device).unwrap();
        journal.record(&Op::Like { track: kept }).unwrap();
        journal.record(&Op::Like { track: lost }).unwrap();
        drop(journal);
        let tail = dir.0.join(super::store::TAIL);
        let mut bytes = fs::read(&tail).unwrap();
        let last = bytes.len() - 1;
        bytes[last] ^= 0xff;
        fs::write(&tail, bytes).unwrap();

        let repaired = Journal::open(&dir.0, device).unwrap().state();
        let reopened = Journal::open(&dir.0, device).unwrap().state();

        assert_eq!(repaired.likes, vec![kept]);
        assert_eq!(reopened, repaired);
    }
}
