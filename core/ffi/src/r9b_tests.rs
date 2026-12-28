//! Р9б (`docs/work/r9b.md`, «Не проверено» ревью R1, журнал и FFI): ядро не
//! запирается из-за того, что журнал не удаётся записать.
//!
//! - Паника посреди вызова отравляет замок; следующий вызов сворачивает журнал в
//!   снимок и пересобирает проекцию (`Core::with`). Свёртка не удалась (кончилось
//!   место) — раньше отказывал каждый вызов, включая чтения, до перезапуска.
//! - Хвост испорчен, а снимок записать нельзя: отказ сохраняет все подтверждённые данные.
//!
//! Отказ записи имитирован каталогом на месте `snapshot.tmp`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::{fs, io};

use plinth_types::{CoreError, TrackId};

use crate::session::{Core, JOURNAL};
use crate::testing::Scratch;

/// Снимок записать нельзя: на месте временного файла каталог.
fn block_snapshots(dir: &Scratch) -> PathBuf {
    let blocker = dir.0.join(JOURNAL).join("snapshot.tmp");
    fs::create_dir(&blocker).unwrap();
    blocker
}

/// Паника посреди вызова, и сразу после неё записать журнал нельзя: чтения
/// работают, записи честно отвечают ошибкой, а когда место появилось, первая же
/// запись кладёт на диск всё, в том числе правку, о которой сказали «ошибка».
#[test]
fn reads_keep_working_after_a_panic_when_the_journal_cannot_be_saved() {
    let dir = Scratch::new();
    let (kept, refused, after) = (TrackId::new(), TrackId::new(), TrackId::new());
    let core = Core::open(dir.path()).unwrap();
    core.like(kept).unwrap();
    let blocker = block_snapshots(&dir);

    let panicked = core.panic_inside_the_lock();

    assert!(matches!(panicked, Err(CoreError::Internal { .. })));
    let read = core.user_data(kept);
    assert!(read.as_ref().is_ok_and(|data| data.liked), "чтение после паники должно работать: {read:?}");
    let _ = core.like(refused);

    fs::remove_dir(&blocker).unwrap();
    core.like(after).unwrap();
    drop(core);
    let core = Core::open(dir.path()).unwrap();
    for (track, what) in
        [(kept, "лайк до паники"), (refused, "правка, пережившая отказ в памяти"), (after, "лайк после")]
    {
        assert!(core.user_data(track).unwrap().liked, "{what}");
    }
}

/// Повреждён третий кадр: отказ не должен терять ни один из четырёх
/// подтверждённых лайков. После fault проверяются только исходные bytes.
#[test]
fn damaged_third_tail_frame_with_snapshot_blocker_preserves_all_four_likes_twice() {
    let dir = Scratch::new();
    let tracks: Vec<TrackId> = (0..4).map(|_| TrackId::new()).collect();
    {
        let core = Core::open(dir.path()).unwrap();
        for track in &tracks {
            core.like(*track).unwrap();
        }
        for track in &tracks {
            assert!(core.user_data(*track).unwrap().liked, "каждый лайк подтверждён до порчи");
        }
    }
    let tail = dir.0.join(JOURNAL).join("tail");
    let mut bytes = fs::read(&tail).unwrap();
    // Заголовок хвоста — 22 байта, кадр — длина, CRC32 и данные: портим данные третьего кадра.
    let mut at = 22;
    for _ in 0..2 {
        at += 8 + u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
    }
    bytes[at + 8] ^= 0xff;
    fs::write(&tail, &bytes).unwrap();
    block_snapshots(&dir);

    verify_refusal_twice(&dir);
}

/// Уже открытый исправный Core остаётся читаемым при настоящем отказе записи
/// снимка; после снятия blocker следующая запись и reopen сохраняют все лайки.
#[test]
fn healthy_open_with_snapshot_write_blocker_keeps_all_four_confirmed_likes_readable() {
    let dir = Scratch::new();
    let tracks: Vec<TrackId> = (0..4).map(|_| TrackId::new()).collect();
    let core = Core::open(dir.path()).unwrap();
    for track in &tracks {
        core.like(*track).unwrap();
    }
    for track in &tracks {
        assert!(core.user_data(*track).unwrap().liked, "каждый лайк подтверждён до blocker");
    }
    let blocker = block_snapshots(&dir);

    let panicked = core.panic_inside_the_lock();
    assert!(matches!(panicked, Err(CoreError::Internal { .. })), "искусственная паника: {panicked:?}");
    // Первое чтение действительно запускает poison-repair/compact; его отказ
    // оставляет журнал требующим снимка при следующей записи.
    for track in &tracks {
        assert!(core.user_data(*track).unwrap().liked, "подтверждённый лайк читается после паники");
    }
    let write = core.like(TrackId::new());
    eprintln!("snapshot write: {write:?}");
    assert!(
        matches!(&write, Err(CoreError::Storage { message }) if message.starts_with("journal: write snapshot: ")),
        "нужен отказ именно записи снимка: {write:?}"
    );
    for track in &tracks {
        assert!(core.user_data(*track).unwrap().liked, "подтверждённый лайк читается после Storage");
    }

    fs::remove_dir(&blocker).unwrap();
    for track in &tracks {
        assert!(core.user_data(*track).unwrap().liked, "подтверждённый лайк цел после снятия blocker");
    }
    let after = TrackId::new();
    core.like(after).unwrap();
    for track in tracks.iter().chain(std::iter::once(&after)) {
        assert!(core.user_data(*track).unwrap().liked, "все четыре и новая успешная правка целы");
    }
    drop(core);
    let core = Core::open(dir.path()).unwrap();
    for track in tracks.iter().chain(std::iter::once(&after)) {
        assert!(core.user_data(*track).unwrap().liked, "все четыре и новая успешная правка пережили reopen");
    }
}

#[derive(PartialEq, Eq)]
struct InputInventory(BTreeMap<PathBuf, InputEntry>);

#[derive(PartialEq, Eq)]
enum InputEntry {
    Directory,
    File(Vec<u8>),
    Symlink(PathBuf),
    Other(fs::FileType),
}

impl InputInventory {
    fn capture(root: &Path) -> io::Result<Self> {
        let mut inventory = Self(BTreeMap::new());
        inventory.visit(root, Path::new(""))?;
        Ok(inventory)
    }

    fn visit(&mut self, root: &Path, relative: &Path) -> io::Result<()> {
        let path = if relative.as_os_str().is_empty() { root.to_path_buf() } else { root.join(relative) };
        let kind = fs::symlink_metadata(&path)?.file_type();
        // Исключается только обычный lock непосредственно в корне.
        if relative == Path::new("lock") && kind.is_file() {
            return Ok(());
        }
        let entry = if kind.is_symlink() {
            InputEntry::Symlink(fs::read_link(&path)?)
        } else if kind.is_dir() {
            InputEntry::Directory
        } else if kind.is_file() {
            InputEntry::File(fs::read(&path)?)
        } else {
            InputEntry::Other(kind)
        };
        self.0.insert(relative.to_path_buf(), entry);
        if kind.is_dir() {
            for child in fs::read_dir(&path)? {
                self.visit(root, &relative.join(child?.file_name()))?;
            }
        }
        Ok(())
    }

    fn compare(&self, expected: &Self, prefix: &str, failures: &mut Vec<String>) {
        for (path, entry) in &expected.0 {
            match self.0.get(path) {
                None => failures.push(format!("{prefix}: missing input {}", path.display())),
                Some(actual) if actual != entry => {
                    failures.push(format!("{prefix}: input type, bytes or link changed: {}", path.display()));
                }
                Some(_) => {}
            }
        }
        for path in self.0.keys() {
            if !expected.0.contains_key(path) {
                failures.push(format!("{prefix}: unexpected input {}", path.display()));
            }
        }
    }
}

fn verify_refusal_twice(dir: &Scratch) {
    const MESSAGE: &str = "Невозможно определить актуальные данные библиотеки. Доступные исходные файлы сохранены.";
    // Все writer закрыты, fault/blocker уже установлены: далее никаких SQL-open.
    let expected = InputInventory::capture(&dir.0).expect("initial input inventory must be readable");
    let mut failures = Vec::new();
    for index in 0..2 {
        let prefix = format!("open #{}", index + 1);
        let outcome = match Core::open(dir.path()) {
            Err(CoreError::Unavailable { message }) => {
                if message != MESSAGE {
                    failures.push(format!("{prefix}: expected refusal message {MESSAGE:?}, actual {message:?}"));
                }
                format!("Unavailable({message:?})")
            }
            Err(error) => {
                failures.push(format!("{prefix}: expected Unavailable, actual {error:?}"));
                format!("{error:?}")
            }
            Ok(core) => {
                drop(core);
                failures.push(format!("{prefix}: expected Unavailable, actual Ok(Core)"));
                "Ok(Core), closed".to_owned()
            }
        };
        match InputInventory::capture(&dir.0) {
            Ok(actual) => {
                eprintln!("{prefix}: {outcome}, inventory_exact={}", actual == expected);
                actual.compare(&expected, &prefix, &mut failures);
            }
            Err(error) => {
                eprintln!("{prefix}: {outcome}, input inventory unreadable: {error}");
                failures.push(format!("{prefix}: input inventory unreadable: {error}"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
