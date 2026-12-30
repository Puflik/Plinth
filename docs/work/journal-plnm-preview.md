# journal-plnm-preview — чистый UniFFI-предпросмотр полного PLNM-набора

> Файл задачи для исполнителя; порядок — `docs/work/README.md`.

- **Ветка:** `work/journal-plnm-preview` · **Ворктри:** `/home/puflik/src/Plinth-journal-plnm-preview`.
- **Основа:** `main`/подготовленная база `c363ef05814591453f9deda018bc78e6dd3b7a10` · **Коммит тестов:** `7c358d332e768b0df15ebf57969b5a6adab837d3`.
- **Откуда:** принятое Astra-решение `journal-plnm-design-20261231.md:48–100,165–201`; границы `journal-m110-design-20261230.md:192–205,279–290` в основном клоне.
- **Данные пользователя:** да, внешний журнал; только анализ переданных копий.
- **Исследование и ревью:** `gpt-6-astra`, `max`.
- **Планировщик фактически:** `gpt-6.1-sol`, `xhigh`; назначение координатора, без подагентов.
- **Исполнитель:** `gpt-6.1-sol`, `high`; узкая Rust/UniFFI-обёртка принятого inspector.
- **План до реализации:** Astra `max` обязан проверить этот план/тесты; пока не разрешён.

## Цель

Kotlin передаёт уже захваченный **полный** именованный PLNM-набор без открытия Core и получает отдельные сведения обо всех копиях; сохранённое предложение можно строго сравнить с повторным полным захватом.

## Контекст

Читать названные диапазоны принятых решений; `core/sync/src/mirror/strict.rs`; `core/ffi/src/returned_journal_preview.rs` как образец `panic::guard`/UniFFI и категорий ошибок. Низкоуровневые формат/schema/containment проверки уже защищены `core/sync/tests/journal_plnm_inspect.rs`, повторять их полностью здесь не нужно. Граф отстаёт; координатор сверил CODEX/граф перед назначением. M110/E49 этим шагом не закрываются.

## Решение

Экспортировать из корня `plinth-ffi` самостоятельный объект и следующие UniFFI DTO; новые продуктовые budgets/defaults не вводить:

```rust
pub struct PlnmFile { pub name: String, pub content: Vec<u8> }
pub struct PlnmInput { pub source_id: String, pub files: Vec<PlnmFile> }
pub struct PlnmPreviewLimits {
    pub max_files: u64,
    pub max_total_bytes: u64,
    pub max_total_name_bytes: u64,
    pub max_source_id_bytes: u64,
}
pub enum PlnmRelation {
    NamedSuperseded,
    ContainedInNamedSuperseded,
    Unclassified,
}
pub struct PlnmFileSummary {
    pub name: String,
    pub written_at_millis: i64,
    pub likes: u64,
    pub playlists: u64,
    pub plays: u64,
    pub relation: PlnmRelation,
}
pub struct PlnmSummary {
    pub files: Vec<PlnmFileSummary>,
    pub superseded: Vec<String>,
}
// #[derive(uniffi::Object)], #[uniffi::export], constructor inspect:
pub struct PlnmPreview { /* original input, limits, immutable summary */ }
impl PlnmPreview {
    pub fn inspect(input: PlnmInput, limits: PlnmPreviewLimits)
        -> Result<std::sync::Arc<Self>, plinth_types::CoreError>;
    pub fn summary(&self) -> Result<PlnmSummary, plinth_types::CoreError>;
    pub fn recheck(&self, current: PlnmInput) -> Result<bool, plinth_types::CoreError>;
}
```

Каждый экспорт проходит `panic::guard`. `source_id` непустой, непрозрачный, сравнивается буквально; это не путь и не команда чтения. До добавочных аллокаций: проверить число файлов, checked-сумму всех content bytes с PLNM headers, checked-сумму UTF-8 bytes имён и UTF-8 bytes source_id против **явных** limits; сохранить существующий strict-потолок суммарных bytes 256 MiB. UniFFI уже выделил входные owned данные; новых копий/Vec для NamedPlnm/CRC/Yrs до preflight нет. Лимиты из u64 передавать в usize без wrap/truncation; объявленный предел больше usize::MAX означает отсутствие более узкой границы на этой платформе, а не новый отказ. CPU/RSS и allocator abort не обещаются.

После preflight использовать ровно `mirror::strict::inspect_plnm` для всего набора; не tolerant `inspect_named`, не отдельную инспекцию выбранного файла. Сохранять исходные owned input/limits; summary — независимые counts/u64 и literal signed millis каждой копии, все три relations без отбрасывания копий; superseded — canonical DeviceId strings в детерминированном BTreeSet-порядке. Malformed/Incomplete → CoreError::Unavailable, Unsupported/ResourceLimit → Storage; пустой source_id → Parse, FFI preflight limit → Storage; причины непустые, без включения source_id/имён.

`recheck` сначала повторяет тот же строгий полный анализ с сохранёнными limits. Невалидный новый набор → Err, валидный иной → false. True только при том же source_id, полном наборе буквальных уникальных имён и **всех** исходных bytes, независимо от порядка перечисления. Изменённые даже невыбранные копии/markers не теряются. Любой результат recheck не меняет исходное предложение; summary возвращает отдельный owned DTO. Recheck — сравнение, не разрешение записи/восстановления.

## Инварианты

- Не открывать Core/Journal/Database/пути из source_id; не писать никакие originals/private state.
- Весь переданный набор валидируется или отвергается целиком; отсутствие/недоступность реально не переданного файла этим API не обнаруживается.
- Имена literal: без trim/casefold/basename/Unicode normalization и фильтра расширений; дубликаты запрещает strict inspector.
- Ни время, ни counts, ни relation/Ok/true не разрешают выбор, объединение, удаление либо восстановление.
- Нет write/recovery, выбора файлов, SAF/UI/capture, activation, настройки папки либо новых продуктовых решений.

## Файлы

- **Менять исполнителю:** новый `core/ffi/src/plnm_preview.rs`; `core/ffi/src/lib.rs` только production module/re-exports; `docs/work/journal-plnm-preview.md` только «Отчёт исполнителя».
- **Планировщик меняет:** этот документ, новый `core/ffi/src/plnm_preview_tests.rs`, одну `#[cfg(test)] mod plnm_preview_tests;` регистрацию в `core/ffi/src/lib.rs`.
- **Не трогать:** все остальные файлы, low-level inspector/его тесты, existing ReturnedJournal preview/capture, Core, Kotlin/UI, зависимости, AGENTS, CHANGELOG, tasks, decisions, план, релизы.
- **Защищённые тесты:** `core/ffi/src/plnm_preview_tests.rs` и test-only регистрация; не менять/удалять/глушить; прежние защищённые baselines сохраняются.

## Тесты (в коммите тестов)

1. Все relations, независимые counts, i64::MIN/MAX и отрицательный millis; полный детерминированный список superseded, ни одна копия не исчезает.
2. Повтор/перестановка, literal имена и непрозрачный source_id; различия case/Unicode/путеподобных имён не нормализуются.
3. Recheck различает валидные source/name/bytes/набор, включая marker и его исчезновение, даже при тех же counts.
4. Ошибка любой, в том числе невыбранной копии: CRC, unsupported, incomplete, CRC-correct invalid Yrs; отдельные strict-кейсы уже ниже.
5. Empty/duplicate имена, пустой набор/source_id отвергаются; immutable summary сохраняется после false/Err и изменения возвращённого DTO.
6. Переданные count/bytes/UTF-8 names/source budgets: точная граница проходит, каждое превышение даёт Storage прежде malformed parsing; те же limits применяются recheck.
7. Нет файловых изменений в readonly originals и полного дерева fixture; непрозрачный отсутствующий source path не создаётся.

До production ожидается compilation-RED только из-за отсутствующих новых публичных типов/API, не syntax/dependencies/fixtures.

## Проверки

Из `core/`, общие env для всех cargo-проверок:

```sh
export CARGO_TARGET_DIR=/home/puflik/src/Plinth-journal-ffi-expectations/core/target
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=2
cargo +1.98.1 test --locked --offline -p plinth-ffi --lib plnm_preview_tests -- --test-threads=1
cargo +1.98.1 test --locked --offline -p plinth-ffi --lib -- --test-threads=1
cargo +1.98.1 clippy --locked --offline -p plinth-ffi --all-targets -- -D warnings
cargo +1.98.1 fmt --all -- --check
```

База координатора: `/tmp/plinth-plnm-72sokM18/wire-ffi.log`, 305 PASS / один известный M110 FAIL; не менять/глушить M110. После реализации новые проверки должны быть GREEN, прежний M110 фиксировать отдельно. Защиту сверить `git diff <test-commit> HEAD -- core/ffi/src/plnm_preview_tests.rs` (пусто), регистрацию отдельно; `git diff --check`.

## Готово, когда

Новые тесты GREEN, UniFFI exports/генерируемый Kotlin принимают этот самостоятельный API; limits/order/паникозащита проверены код-ревью, допустимый diff и неизменная защита подтверждены независимым Astra max. Достаточность реального захвата папки и восстановление остаются отдельными задачами.

## Остановиться и написать, если

Защита кажется неверной, нужны новые решения/API/файлы, требуется обход strict inspector либо проверки упали дважды подряд (одна попытка исправления). Не писать main/не rebase/не merge; коммиты только в work/journal-plnm-preview, push делает координатор.

## Ход планировщика

2026-12-31, `gpt-6.1-sol`, `xhigh`: правила/шаблон и принятые диапазоны прочитаны; scope — только PLNM UniFFI preview; сигнатуры переданы координатору для Kotlin-пробы. Защита подготовлена: восемь тестов; первый RED завершился ровно одним E0432 — отсутствуют только шесть новых экспортируемых типов. Лог `/tmp/plinth-folder-1W2oFffF/red.log`; production не менялся, только test-регистрация. Финальные RED и `cargo +1.98.1 fmt --all -- --check` повторены после уточнения защиты всех четырёх bytes-наборов и UTF-8 source_id: ровно один E0432; fmt и `git diff --check` PASS. Запуск RED использовал эквивалентный `--manifest-path core/Cargo.toml` из корня worktree. Иных файлов в diff нет. Тесты не исполнялись, поскольку API ещё отсутствует; полный baseline не перезапускался, используется свежая база координатора. Далее — два локальных коммита, без push.

## Отчёт исполнителя

2026-12-31, фактически `gpt-6.1-sol`, `high`, без подагентов. Прочитаны AGENTS/README/AGENT_ROLES и вводный диапазон CODEX, задача, предварительный допуск Astra max `journal-plnm-preview-pre-20261231.md`, принятые диапазоны решения и strict/ReturnedJournal образец. Граф отстаёт, координатор сверил его до назначения; compilation-RED принят из `/tmp/plinth-folder-1W2oFffF/red.log`. Production реализует предварительную проверку четырёх явных budgets с checked-суммами/256 MiB и saturating u64→usize, полный strict inspector, owned immutable summary, полный bytes recheck без нормализации или открытия source. Проверки завершены: targeted PLNM — 8 PASS; полный FFI — 313 PASS / 1 прежний M110 FAIL (`startup_preflight_tests::m110_returned_snapshot_and_tail_without_sql_or_device_requires_choice_twice`), ровно известное падение базы 305/1 плюс восемь новых PASS. Логи: `/tmp/plinth-folder-1W2oFffF/{targeted,full,clippy}.log`. `clippy --all-targets -- -D warnings`, `fmt --all -- --check` и `git diff --check` PASS. Guard: защищённый файл побайтово неизменен против `7c358d3`, список всех test-only регистраций в lib.rs тот же. Коррекции после проверок не потребовались; M110 вне scope не менялся. Экспорт UniFFI компилируется; generated Kotlin/AVD проверяет координатор отдельно. Локальный коммит, push и независимая приёмка оставлены координатору.

## Ревью

_Требуется Astra max перед реализацией и независимо после неё._

Планировщик: опорный коммит `7c358d332e768b0df15ebf57969b5a6adab837d3` содержит только задание, защищённый файл и test-регистрацию. Второй локальный коммит фиксирует этот SHA; push оставлен координатору. Исполнитель не допущен до Astra max.
