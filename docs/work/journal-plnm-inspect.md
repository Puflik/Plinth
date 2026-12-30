# journal-plnm-inspect — чистая строгая инспекция именованных PLNM

> Файл задачи исполнителю по `docs/work/TEMPLATE.md`; исполнитель меняет только свой отчёт.

- **Ветка:** `work/journal-plnm-inspect` · **Ворктри:** `/home/puflik/src/Plinth-journal-plnm-inspect`.
- **Основа:** `main` на `e6852c0483354bbd38c72ecb9bb77802d3bb8970` · **Коммит тестов:** `5cff77c91ecd16cc0153bac9f47f982844d9a106` (первый в ветке).
- **Откуда:** принятое предварительное ревью `docs/work/journal-plnm-design-20261231.md` (основной worktree), строки 48–165, 202–251; M110/E49 этим шагом не закрываются.
- **Данные пользователя:** да; полные CRDT-снимки, удаления и запрет оживления superseded.
- **Исследование и ревью:** `gpt-6-astra`, `max`.
- **Планировщик:** запланирован и фактически использован `gpt-6.1-sol`, `xhigh`.
- **Исполнитель:** `gpt-6.1-sol`, `high`; ограниченная Rust-реализация утверждённого контракта.
- **План до реализации:** ОБЯЗАТЕЛЬНО отдельное Astra max ревью конкретного задания и всей защиты; ещё не выполнено, исполнитель не начинает код до принятия.

## Цель

Строго проверять весь переданный именованный набор PLNM без записи и выбора восстановления. Вернуть собственные сведения всех копий, union superseded и факты их отношения к прямо заменённым снимкам.

## Контекст

Прочитать `core/sync/src/mirror/format.rs:6–54`, `core/sync/src/journal/inspect.rs:1–220`, `core/sync/src/journal/stale.rs:1–43`, `core/sync/src/journal/doc.rs:62–115`, защищённый integration-файл целиком (менее 9 тыс. токенов). Поведение регрессий — `journal/inspect_tests.rs`, `journal/inspect_history_tests.rs`, `tests/mirror.rs`, `tests/r9e_stale_copies.rs`; читать нужные тесты, не весь проект. Граф отстаёт, код и принятое решение первичны.

## Решение

Новый публичный модуль `mirror::strict` предоставляет точный API:

```rust
use std::collections::BTreeSet;
use plinth_types::{DeviceId, Timestamp};
use crate::journal::inspect::InspectError;

pub struct NamedPlnm<'a> {
    pub name: &'a str,
    pub bytes: &'a [u8],
}
pub struct PlnmLimits {
    pub max_files: usize,
    pub max_total_bytes: usize,
    pub max_total_name_bytes: usize,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlnmRelation {
    NamedSuperseded,
    ContainedInNamedSuperseded,
    Unclassified,
}
pub struct PlnmFileInspection<'a> {
    pub name: &'a str,
    pub written_at: Timestamp,
    pub likes: usize,
    pub playlists: usize,
    pub plays: usize,
    pub relation: PlnmRelation,
}
pub struct PlnmSetInspection<'a> {
    pub files: Vec<PlnmFileInspection<'a>>,
    pub superseded: BTreeSet<DeviceId>,
}
pub fn inspect_plnm<'a>(
    files: &[NamedPlnm<'a>],
    limits: PlnmLimits,
) -> Result<PlnmSetInspection<'a>, InspectError>;
```

1. Пустой набор → `Incomplete`. До Yrs, CRC и коллекций результата проверить `max_files`, checked-сумму всех bytes и UTF-8 bytes имён, caller limits и абсолютные 256 MiB для суммы **целых файлов, включая заголовки**. Превышение/overflow → `ResourceLimit`; defaults и продуктовые бюджеты не вводить.
2. После лимитов проверить обязательное непустое уникальное имя: нарушение → `Malformed`. Сравнение буквально, без trim/casefold/basename/нормализации, требований `.journal` или UUID. Далее разбирать и возвращать строки в порядке имени.
3. PLNM: заголовок 17 bytes; короче/пустой файл → `Incomplete`; иной magic → `Malformed`; версия >1 → `Unsupported`, 0 → `Malformed`. Signed timestamp сохранять буквально. Полное отсутствие payload → `Incomplete`; неверный CRC, ошибочный Yrs v2 или его неиспользованный хвост → `Malformed`. После собственной проверки версии/заголовка допустим существующий `format::decode`; его tolerant поведение не менять.
4. Каждый snapshot независимо полон: точный расход Yrs, apply в отдельный Doc, pending update/delete set → `Incomplete`, неверный компонент известного корня/unreadable/projection error → `Malformed`. Соседние файлы не восполняют зависимости. Сохранять существующую политику неизвестных корней. Весь новый путь, включая containment, закрыть `catch_unwind`: паника → `Malformed`. Ошибка любого файла отменяет весь результат.
5. Собрать set union superseded из **каждого отдельно проверенного state**, включая прежние копии. Нельзя брать пометки только из выбранного или общего слитого state. Ничего не удалять и не дописывать Supersede.
6. Прямой `NamedSuperseded` — точный существующий `name.starts_with(device.to_string())` по любому DeviceId из union. Остальные проверять существующим чистым `journal::contained_in(&held, snapshot)`, где held содержит **все и только прямо именованные прежние** в детерминированном порядке. True → `ContainedInNamedSuperseded`, false → `Unclassified`. При отсутствии прямо прежних все `Unclassified`, даже пустой документ; containment с пустым held для классификации не вызывать. Найденных предков к held итеративно не добавлять.
7. Counts и timestamp принадлежат конкретному файлу. Все rows остаются; никаких объединённых counts, свежей/лучшей/выбранной копии и автоматического разрешения разошедшихся источников.

Разрешён внутренний helper в `journal/inspect.rs`:

```rust
pub(crate) fn inspect_snapshot_v2(
    bytes: &[u8],
) -> Result<JournalState, InspectError>;
```

Он принимает сырой полный Yrs v2 и переиспользует существующие update/финальную проверку Doc/projection. Можно вынести общий финальный strict-блок в приватную функцию, сохранив поведение `inspect_journal`. Не оборачивать PLNM в выдуманный PLNJ с ID/seq; tolerant `state_of/check_snapshot` не заменяют strict helper. Публичный snapshot-import API не появляется.

## Инварианты

- Инспектор принимает только переданные именованные bytes и пределы; не открывает Journal/Core/Database, ничего не пишет, не ремонтирует, не активирует, не генерирует установку/JournalMark.
- Повтор/перестановка дают одинаковый отсортированный результат, исходные bytes/имена сохранены; нет частичного успеха и фильтра по расширению.
- Полная история вставок/удалений определяет containment, а не три counts/state vector. Дополнительные паспорта и superseded также учитываются.
- `Unclassified` не означает Live/Recoverable; остальные отношения тоже не разрешают пропуск/удаление/восстановление. `Ok` не доказывает полноту реальной папки, доступ или provenance имён.
- Budgets не обещают жёсткий CPU/RSS-предел Yrs; allocator abort/OOM не превращаются в Result. SAF/capture/confirm/originals/conflict/recovery/activation остаются будущими задачами.

## Файлы

- **Менять исполнителю:** `core/sync/src/mirror/strict.rs` (новый); `core/sync/src/mirror/mod.rs` (только `pub mod strict;`); `core/sync/src/journal/inspect.rs` (raw-v2 helper и узкий общий завершающий strict-блок); `docs/work/journal-plnm-inspect.md` (только «Отчёт исполнителя»).
- **Не трогать:** всё остальное, явно `mirror/format.rs`, `journal/stale.rs`, другие модули/зависимости, FFI/Android, startup/recovery, существующие tests, CHANGELOG/tasks/decisions/AGENTS и план.
- **Защищённые тесты:** `core/sync/tests/journal_plnm_inspect.rs` из опорного коммита; не менять, не удалять, не глушить и не ослаблять. Новые production-файлы сверх списка запрещены.

## Тесты (написаны в коммите тестов)

25 независимых `#[test]` в одном отдельном integration-файле:

| Сценарий | Наблюдаемый результат |
|---|---|
| Одна/несколько v1, signed min/max timestamps | Собственные counts (likes/playlists/plays) и неизменные часы, все rows отсортированы. |
| Повтор/перестановка | Те же rows/superseded, сохранённые bytes/имена. |
| Пустой корректный Yrs/полный снимок после удаления | Нулевые counts допустимы, при отсутствии прямо прежних `Unclassified`. |
| Пустой набор/имя, одинаковый дубликат | `Incomplete`/`Malformed`; равные bytes дубликат не оправдывают. |
| Регистр/пробелы/UTF-8/разные пути с одним basename | Буквально разные уникальные имена сохраняются без нормализации. |
| Все 0–16 bytes заголовка, отсутствующий payload | `Incomplete` отдельно и рядом с годным. |
| CRC/magic/версии 0 и 2/мусор Yrs/trailing garbage/обрезанный payload | Точная категория; CRC пересчитан для внутренних ошибок; версия 0 по-прежнему читается tolerant decode. |
| Несколько разных ошибок, перестановка | Категория первого файла в порядке имени. |
| Три caller limits, точная граница и превышение | Равенство допустимо; превышение → `ResourceLimit` до duplicate names/CRC/Yrs. UTF-8 считается bytes. |
| Hard 256 MiB и +1 byte | На границе разбор доходит до `Unsupported`, выше → `ResourceLimit`; 64 KiB borrowed buffer без большой аллокации payload. |
| Missing insert/delete dependencies | `Incomplete`, даже при полном соседнем снимке; fixture проверяет реальный pending. |
| Нечитаемая запись/противоположный компонент каждого из 11 корней | `Malformed`, нулевые counts/unreadable tolerant чтения не скрывают структурную ошибку. |
| Play duration overflow и известный apply-panic corpus yrs | `Malformed`, наружу не выходит unwind. |
| Пометки в отдельных валидных снимках с совпавшими CRDT IDs | Union собирается до возможной потери одной пометки при слиянии. |
| Повреждённая прямо NamedSuperseded копия | Нельзя пропускать strict-проверку даже для заведомо прежней копии. |
| Пометка лишь в прежней копии и цепочка двух замен | Полный union, прежние имена `NamedSuperseded` независимо от порядка/часов. |
| Provider suffix/неродственный prefix/uppercase UUID | Существующий literal starts_with, отсутствие совпадения не даёт NamedSuperseded. |
| Предок, union двух прямо прежних, независимая та же проекция | `ContainedInNamedSuperseded` только по полной истории всех held, независимый → `Unclassified`, rows сохранены. |
| Новое удаление при прежних counts/state vector | `Unclassified`; fixture проверяет разный delete set. |
| Дополнительный паспорт/пометка при тех же counts | `Unclassified`, дополнительная пометка в union. |
| Разошедшиеся полные копии одного предка/разные часы | Отдельные строки, без выбора или автоматического слияния. |

На исходном `e6852c0` `mirror::strict` отсутствует; допустим compile-RED по утверждённому новому API. Это не подтверждает runtime fixture: их выполнение обязательно после реализации. Защита не требует production-заглушки ради компиляции.

## Проверки

Запускать из `core/` с явно согласованным target (этот запуск последовательный, конкурентных сборок нет):

```bash
export CARGO_TARGET_DIR=/home/puflik/src/Plinth-journal-ffi-expectations/core/target
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=2
cargo +1.98.1 test --locked --offline -p plinth-sync --test journal_plnm_inspect -- --test-threads=1
cargo +1.98.1 test --locked --offline -p plinth-sync --lib inspect_tests -- --test-threads=1
cargo +1.98.1 test --locked --offline -p plinth-sync --lib inspect_history_tests -- --test-threads=1
cargo +1.98.1 test --locked --offline -p plinth-sync --test mirror --test r9e_stale_copies -- --test-threads=1
cargo +1.98.1 test --locked --offline -p plinth-sync --lib mirror -- --test-threads=1
cargo +1.98.1 test --locked --offline -p plinth-sync --lib stale -- --test-threads=1
cargo +1.98.1 clippy --locked --offline -p plinth-sync --all-targets -- -D warnings
rustfmt +1.98.1 --edition 2024 --check sync/src/mirror/strict.rs sync/src/mirror/mod.rs sync/src/journal/inspect.rs sync/tests/journal_plnm_inspect.rs
git diff --check
```

Координатор проверяет неприкосновенность защиты: `git diff <коммит-тестов> HEAD -- core/sync/tests/journal_plnm_inspect.rs` пуст. Существующие protected baselines сохраняются. Дополнительный общий Rust-прогон/внешний пример выполняет координатор; Android/SAF здесь не проверяются.

## Готово, когда

- Astra max принял точный план/защиту **до production**, замечания устранены без самостоятельного расширения контракта.
- Новая защита выполняется GREEN, старые strict/history/tolerant mirror/stale регрессии зелёные; fmt/Clippy/diff check проходят.
- Изменены только разрешённые production-файлы и отчёт; защита неизменна, нет записи, фильтра копий, неявного recovery/активации.
- Финальное независимое Astra max ревью проверило точный diff/инварианты/helper-регрессии и CI; координатор решает о дальнейшем слиянии.

## Остановиться и написать, если

- Защищённый тест кажется неверным или helper требует выйти за список файлов: вопрос в отчёте, до расширения — ревью.
- Проверка после единственной попытки исправления снова падает; сохранить отчёт/коммит, дальше решает координатор. Ожидаемый compile-RED отсутствующего API сюда не относится.
- Нужны продуктовый выбор, объединение разошедшихся источников или доказательство реального capture: этот контракт таких решений не даёт.

## Отчёт планировщика

Фактически `gpt-6.1-sol`, `xhigh`, основа `e6852c0`. Прочитаны AGENTS/README/AGENT_ROLES/TEMPLATE, ограниченные CODEX и принятое решение; применены rust-testing/tdd-workflow/git-workflow. Граф отстаёт; query ранее выполнил координатор. Production не изменён. Базовый прогон **координатора**: 257 PASS, `/tmp/plinth-plnm-72sokM18/baseline.log`.

Подготовлены 25 тестов. Первый compile-прогон дополнительно обнаружил отсутствующий импорт `EntityId` (E0599); единственная корректировка — этот импорт. После исправления импорта и дополнения защиты подтверждён окончательный compile-RED: exit 101, **единственный E0432** `plinth_sync::mirror::strict`; `/tmp/plinth-plnm-72sokM18/red.log`. Scoped rustfmt `--check` и `git diff --check` PASS. Runtime новых тестов/Clippy до реализации не выполнены: модуль отсутствует. Безопасный runtime fixture для usize-overflow не создавался; checked-суммы проверяются в независимом code review. Производственные файлы не менялись; push выполняет координатор.

## Отчёт исполнителя

Фактически `gpt-6.1-sol`, `high`; начало на `2ff41ab` в назначенном worktree/ветке. Прочитаны AGENTS/README/AGENT_ROLES, точный план, 25 защищённых тестов и допуск Astra max `journal-plnm-pre-20261231.md` из основного worktree; применены rust-patterns/rust-testing/git-workflow. Граф устарел, query и CODEX проверены координатором. Назначенный соседний worktree требует sandbox escalation для записи; первая попытка записи не внесла изменений.

Реализован новый `mirror::strict`: checked aggregate budgets до коллекций/CRC/Yrs, буквальные уникальные имена и сортировка, собственная строгая проверка PLNM версии/пустого payload, независимый strict raw-v2 helper на отдельный Doc, union пометок каждого state до containment, сохранение всех индивидуальных counts/timestamps. Held содержит только прямо именованные superseded в порядке имени; ancestors не добавляются, при пустом held containment пропускается. Весь новый путь закрыт catch_unwind. В `journal::inspect` вынесен общий финальный strict-блок без изменения проверок pending/компонентов/unreadable/projection; tolerant decode и остальные файлы не менялись.

**СТОП: первый runtime дал 24 PASS / 1 FAIL**, exit 101: `crc_valid_yrs_apply_panic_is_reported_as_malformed_without_unwinding`. `/tmp/plinth-plnm-72sokM18/targeted.log`. Использованы ровно согласованные target/profile/jobs и команда задания. Падение — Yrs `updates/encoder.rs:268`, `attempt to subtract with overflow`: защищённый fixture перекодирует известный v1 apply-panic corpus через `Update::decode_v1(&raw_v1)?.encode_v2()` до входа в `inspect_plnm` и до тестового `catch_unwind`. Новая реализация в этом fixture ещё не вызывается. Согласно правилу сомнительного защищённого теста работа остановлена и вопрос передан координатору; защита не изменена, корректировка production не предпринималась. Нужна проверка/решение планировщика или независимого ревьюера о создании корректного v2 panic-fixture; исполнитель не меняет тесты или профиль ради GREEN.

Scoped rustfmt --check, git diff --check и сравнение защищённого файла с `5cff77c` PASS. Регрессии и Clippy ещё не запускались из-за обязательного останова; 25 PASS не достигнуты. Полный plinth-sync/FFI и push остаются координатору. Коммит содержит только три разрешённых production-файла и этот раздел отчёта.

## Ревью

_Независимый Astra max: до кода и после, коммит ревью, неизменность защиты, CI, инварианты и итог._

## Корректировка fixture планировщиком

Фактически `gpt-6.1-sol`, `xhigh`; назначена координатором на `084d7ac`, защита `5cff77c`. Прочитаны AGENTS/README/AGENT_ROLES/TEMPLATE и ограниченный CODEX; применён rust-testing. Окна 74%/27% и устаревший граф проверены координатором. Изменять разрешено только тело `crc_valid_yrs_apply_panic_is_reported_as_malformed_without_unwinding`, необходимые импорты и этот отчёт; production и остальные тесты не изменяются.

Исходное падение подтверждено `/tmp/plinth-plnm-72sokM18/targeted.log`: 24 PASS / 1 FAIL, underflow в `EncoderV2::write_ds_clock` до инспектора. Сохранены два нулевых GC-блока исходного r9b corpus; их clock установлен в ноль, неперекодируемый неупорядоченный delete set и неиспользованный хвост удалены. Новые предусловия отдельно требуют валидный PLNM/CRC, полный decode v2 без хвоста и реальную панику только при `apply_update`, вне декодирования; исходные assertions Malformed/отсутствия внешнего unwind сохранены. Проверка выполняется targeted-only с исходными target/profile/jobs; результат будет дописан после запуска.

**СТОП после единственной корректировки:** `/tmp/plinth-plnm-72sokM18/fixed.log`, exit 101, **24 PASS / 1 FAIL**. Новый fixture успешно сформирован, CRC проверен, `Update::decode` v2 завершился без неиспользованного хвоста; однако `apply_update` не паникует, поэтому новое усиленное предусловие честно падает (`fixture must panic while applying the fully decoded v2 update`). Это не подтверждённый apply-panic fixture, GREEN не достигнут. Ни одного утверждения не ослаблено; исходные проверки `Malformed` сохранены. Повторных корректировок, расширения исследования Yrs, отключения overflow, production-изменений и push не выполнялось. Координатор уведомлён сразу после падения. Кандидат не принят новой защищённой базой; прежний принятый SHA `5cff77c91ecd16cc0153bac9f47f982844d9a106` сохранён в шапке.

Scoped rustfmt `--check`, `git diff --check` и программное сравнение внешнего текста теста с `084d7ac` выполняются при фиксации; остальной файл тестов должен быть побайтово неизменным. Новый SHA кандидата будет закреплён отдельным коммитом отчёта. Дальнейшее исправление требует решения координатора/независимого ревью, поскольку выделенная попытка исчерпана.

Коммит проверенного по объёму, но **не прошедшего runtime кандидата защиты**: `aeb3921d93c19b7b2607ee0fb694702a58719cad`; до решения координатора этот SHA не заменяет принятую базу. Scoped rustfmt `--check`, `git diff --check`, неизменность всех байтов тестового файла вне назначенного теста и сохранность исходных assertions — PASS. Diff: `/tmp/plinth-plnm-72sokM18/fixture.diff`.
