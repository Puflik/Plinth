# journal-returned-preview — чистый FFI-предпросмотр захваченного PLNJ

> Файл задачи по `docs/work/TEMPLATE.md`; исполнитель меняет только отчёт.

- **Ветка:** `work/journal-returned-preview` · **Ворктри:** `/home/puflik/src/Plinth-journal-returned-preview`
- **Основа:** `125dfadb6e6847739160934105bef926d1580dc4` · **Коммит тестов:** `8c7da55b0e7249afa4aec319178ad74327a8a59a` (первый в ветке).
- **Откуда:** `docs/work/journal-m110-design-20261230.md`, строки 47–200, 341–362 основного клона.
- **Данные пользователя:** да, returned PLNJ; без восстановления, активации и записи.
- **Исследование и ревью:** `gpt-6-astra`, `max`.
- **Планировщик:** фактически `gpt-6.1-sol`, `xhigh`.
- **Исполнитель:** запланирован `gpt-6.1-sol`, `high`, ограниченный Rust/UniFFI по утверждённому контракту.
- **План до реализации:** ОБЯЗАТЕЛЕН независимый Astra max по фактическому коммиту плана и защиты; пока не выполнен, production запрещён.

## Цель

Предпросмотреть строго прочитанный захваченный PLNJ в отдельном UniFFI-объекте и сравнить новый захват с исходным без открытия Core и записи файлов. M110 остаётся открытым, recovery и Android не входят в этот шаг.

## Контекст

Прочитаны AGENTS.md, docs/work/README.md, AGENT_ROLES.md, TEMPLATE.md, нужные разделы CODEX.md; исследовательский контракт из основного клона. Граф по сообщению координатора устарел, coordinator уже выполнил graphify/CODEX; код проверяется непосредственно. Лимиты перед назначением от координатора: 56% пятичасового/24% недельного окна; подагенты не запускались. Не один в репозитории; чужие изменения не отменять.

Нужные файлы: core/sync/src/journal/inspect.rs (20–166: точный вход, ошибки, лимиты и layouts); core/sync/src/journal/mod.rs (87–225: только создание fixtures до захвата); core/ffi/src/lib.rs (подключения, экспорт и panic::guard-контракт). Прежняя защита strict inspector не переносится и не изменяется. M110 опора c250c368e8e6be75544724b3e69e335b44756aa4, online test-модуль 51232b2aba623c8764317d7ffc46aacfb4c11e38, остальные опоры, включая 426bbc4ad2579a73fbf757bfa5b9c133293163b2, сохраняются.

## Решение

Все новые production-типы находятся в новом `returned_journal_preview.rs`, с UniFFI Record/Object. У объекта приватные поля. Точная поверхность принятого исследовательского решения:

```rust
ReturnedJournalFile { name: String, content: Vec<u8> }
ReturnedJournalInput { source_id: String, files: Vec<ReturnedJournalFile> }
ReturnedJournalSummary {
    likes: u64,
    playlists: u64,
    plays: u64,
    latest_changes_may_be_missing: bool,
}
ReturnedJournalPreview::inspect(input: ReturnedJournalInput)
    -> Result<Arc<ReturnedJournalPreview>, CoreError>;
ReturnedJournalPreview::summary(&self)
    -> Result<ReturnedJournalSummary, CoreError>;
ReturnedJournalPreview::recheck(&self, current: ReturnedJournalInput)
    -> Result<bool, CoreError>;
```

`inspect` — UniFFI constructor; все три метода через `panic::guard`. Экспортировать четыре публичных типа через добавочный `pub use` в lib.rs. Не извлекать helpers из session.rs, не менять types.rs/inspector/зависимости.

1. До проверки формы и дополнительных копий проверить число файлов (≤2), сумму bytes с checked arithmetic (≤256 MiB), сумму source_id и имён (≤4096 UTF-8 bytes). Ошибка любого лимита — Storage, с приоритетом над ошибкой формы. Выделение входа UniFFI уже произошло; ограниченный захват до ByteArray остаётся будущему адаптеру.
2. Разрешены только точные имена snapshot и tail, каждое не более одного раза, source_id непустой. Пути, посторонние имена и дубликат — Parse. Snapshot может отсутствовать: передать None inspector, получить Incomplete. Порядок файлов незначим. PLNM не конвертируется.
3. Реальные inspect/recheck вызывают существующий inspect_journal без fallback/ремонта. Malformed/Incomplete → Unavailable, Unsupported/ResourceLimit → Storage; причины внутри категории должны различаться, точный локализованный текст не навязывается тестом. Ошибка формы — Parse, лимита preview — Storage.
4. Summary берёт длины likes/playlists/plays из строго прочитанного JournalState; флаг всегда true. Допустимы пустой seq=0 и пустое состояние после удаления с seq>0. Нули не означают новую установку.
5. Сохранить собственные оригинальные source_id, имена и bytes плюс неизменный summary. snapshot_v2 inspector не заменяет вход; не хранить Core/DB/Journal/Store/активный путь/UUID/tmp/durable intent.
6. Recheck валидирует новый захват тем же inspector, затем сравнивает source_id, состав и все bytes по именам. Только точное совпадение даёт true; корректный новый источник → false, некорректный → Err. Сравнение summary, размера, меток ID/seq, CRC или mtime недостаточно. Перестановка равна.
7. Recheck не обновляет предложение; любой false/Err исключает старое предложение для будущего confirm. Новый источник требует нового объекта и нового предупреждения. Нет сериализации, активации, подтверждения или записи; отмена — выбросить объект.

Этот чистый API не доказывает свежесть захвата, полноту дисковой описи, доступность папки или правильность source_id. Source_id — непрозрачный ключ каталога/tree URI, не DeviceId или journal ID. True не является переносимым разрешением на запись. Будущий confirm сам владеет захватом и использует ровно проверенные затем сохранённые bytes.

## Инварианты

- Никаких Core::open, SQLite, Journal/Store, device/manifest/lock/tmp/служебных файлов в production preview.
- Повреждённый или неполный источник никогда не становится успешным нулевым summary.
- Исходные bytes и summary неизменны после успешного, false и ошибочного recheck.
- Полная опись и все bytes источника сохраняются, никаких исключений для lock.
- Прежние E49/M110 и все protected anchors неизменны; ни recovery, ни выпуск этим шагом не разрешены.

## Файлы

- **Менять исполнителю:** новый core/ffi/src/returned_journal_preview.rs; core/ffi/src/lib.rs только добавлением `mod returned_journal_preview;` и `pub use returned_journal_preview::{ReturnedJournalFile, ReturnedJournalInput, ReturnedJournalPreview, ReturnedJournalSummary};` (rustfmt переносы допустимы); раздел «Отчёт исполнителя» этого файла.
- **Не трогать:** всё остальное, включая старые тесты, session.rs, types.rs, api/online_api.rs, strict inspector, sync/library, зависимости, Android, E49 и M110, CHANGELOG.md, tasks*.md, docs/decisions.md, AGENTS.md и план.
- **Защищённые тесты:** core/ffi/src/returned_journal_preview_tests.rs целиком из первого коммита; его подключение `#[cfg(test)] mod returned_journal_preview_tests;` и все прежние подключения lib.rs неизменны.

Планировщик добавил к lib.rs только этот точный diff относительно основы (новые строки после `mod r9b_tests;`):

```diff
 mod r9b_tests;
+#[cfg(test)]
+mod returned_journal_preview_tests;
 mod session;
```

SHA-256 исходного lib.rs: `fdbce6b6acbf31d2dd902216e3890eea3609fd7a13cd02a72fb5201ed081a9ad`; lib.rs с единственным test-подключением: `c3b6ef3d0cbd953fb0d3cdf3d384867a5cae3e630d7859214d78341892767ddf`.

lib.rs нельзя защитить целиком: ему разрешены два production-добавления. Для проверки использовать точный diff к коммиту тестов: только эти mod/pub use допустимы, никаких удалённых/изменённых старых строк, cfg, модулей или экспортов. Дополнительно сравнить удалением только новых mod/pub use с исходным lib.rs. До запуска исполнителя Astra max подтверждает эту отдельную защиту подключений или дополняет её тестами с новой опорой; обход защиты не допускается. После кода выполнить точную проверку по закреплённому SHA:

```sh
python3 - <<'PY_GUARD'
from pathlib import Path
import re
import subprocess
baseline = subprocess.check_output(["git", "show", "8c7da55b0e7249afa4aec319178ad74327a8a59a:core/ffi/src/lib.rs"]).decode()
current = Path("core/ffi/src/lib.rs").read_text()
module = "mod returned_journal_preview;\n"
assert current.count(module) == 1
current = current.replace(module, "", 1)
export = r"pub use returned_journal_preview::\{\s*ReturnedJournalFile,\s*ReturnedJournalInput,\s*ReturnedJournalPreview,\s*ReturnedJournalSummary,?\s*\};\n"
assert len(re.findall(export, current)) == 1
current = re.sub(export, "", current, count=1)
assert current == baseline, "old lines or protected test connection changed"
PY_GUARD
```

Защита не сводится к наличию строк: сравниваются все прежние bytes после удаления только двух новых разрешённых production-деклараций.

## Тесты (написаны в коммите тестов)

Новый самостоятельный файл вызывает реальный FFI-объект. Fixtures создаются Journal до захвата; expected — явные числа (1/1/1, 2/1/2, 0/0/0), не inspector и не сравниваемый helper. После захвата нет обращения к Journal/Core из preview.

- Snapshot+tail читает дополнительные like/play из tail; SnapshotOnly и доказанный AbsorbedOldTail сохраняют 2/1/2, флаг true. Пустой seq=0 и удалённые лайки seq>0 дают 0/0/0.
- Отсутствие snapshot, truncation tail, CRC tail/snapshot, чужой journal ID и PLNM → Unavailable; newer PLNJ → Storage. Malformed/Incomplete и Unsupported/ResourceLimit имеют разные непустые причины; приёмка не сведена к любому Err.
- Повтор/перестановка дают true; B с теми же bytes, корректно изменённые snapshot/tail при том же ID/seq и трёх числах, компактизация того же состояния → false. Удаление/добавление пустого валидного tail → false. Старый объект после каждого исхода снова принимает исходный захват.
- Пути/имена/дубликаты/лишний файл в пределах двух/пустой source → Parse; 3 файла даже с ошибкой формы → Storage. Суммарные строки source+names проверяются по UTF-8 на точной границе 4096 и после превышения, с приоритетом над формой.
- Малый 30-byte tail с объявленным frame length 256 MiB+1 даёт Storage/ResourceLimit без огромной аллокации. Реальное превышение общего input byte budget и usize overflow не симулируются небезопасными Vec; checked arithmetic/до-копирования и весь 256 MiB лимит отдельно обязательны в ревью production.
- Read-only источник: полная опись, все bytes, permissions, отсутствие новых файлов после двух новых preview; отдельный тест удаляет fixture до inspect/recheck, доказывая работу только по захваченным bytes и отсутствие открытия пути source_id.

Baseline нового API: compilation RED допустим только отсутствующими четырьмя экспортами; после реализации необходим runtime GREEN всех новых тестов. Поддельные production-заглушки ради baseline запрещены.

## Проверки

Рабочий baseline координатора: 270 PASS/1 M110 FAIL, 0 ignored, `/tmp/plinth-journal-damage-sol-ffi.log`; до кода полный повтор не требуется. Общий target разрешён координатором только как build cache, не источник fixtures/кода; не запускать сборки параллельно. Из core, фактическое окружение каждого cargo:

```sh
CARGO_TARGET_DIR=/home/puflik/src/Plinth-journal-ffi-expectations/core/target CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=2 cargo +1.98.1 test --locked --offline -p plinth-ffi --lib returned_journal_preview_tests -- --test-threads=1
```

После реализации той же командой targeted runtime GREEN; затем без фильтра `returned_journal_preview_tests` полный FFI, сохраняя log: прежние 271 имена совпадают с 125dfad, 270 PASS/тот же M110 FAIL и новые GREEN, 0 ignored, никаких новых отказов. Известный полный RED не выдавать за успех 271/271.

Scoped format (из core, не форматировать дерево): `rustfmt +1.98.1 --edition 2024 --check ffi/src/returned_journal_preview.rs ffi/src/returned_journal_preview_tests.rs`; lib.rs проверить `rustfmt +1.98.1 --edition 2024 --config skip_children=true --check ffi/src/lib.rs`. Clippy: то же cargo env, `cargo +1.98.1 clippy --locked --offline -p plinth-ffi --all-targets -- -D warnings`. `git diff --check`, точный список файлов, пустой diff protected test к опоре; точный добавочный diff lib.rs; неизменность всех прежних protected anchors. Записать actual argv/env/exit/logs, runtime и кэш раздельно. Android/backup/CI не заявлять без исполнения.

## Готово, когда

- Astra max проверил фактический план/тестовый SHA до production и точную защиту lib.rs.
- Все новые тесты выполняются GREEN без изменения защиты, игнорирования и подавлений.
- Прежний FFI корпус поимённо сохранён с единственным прежним M110 FAIL; scoped fmt/Clippy/diff зелёные.
- Production diff содержит только чистый модуль и добавочные подключения/экспорт; пользовательские источники не меняются.
- Независимый Astra max проверил реализацию/данные после кода; recovery, Android и выпуск остаются отдельной работой.

## Остановиться и написать, если

- Нужны файлы вне allowlist, изменение защищённого теста или старого подключения lib.rs.
- Не пройден независимый Astra max плана до реализации или контракт оставляет существенный вопрос.
- Проверка снова падает после единственной попытки исправления.
- Preview предлагают превратить в filesystem proof, confirm, восстановление или отказ Core до доступного восстановления.

## Отчёт планировщика

Фактически gpt-6.1-sol/xhigh, только план и защита. Обычная запись в sibling-worktree получила EROFS; назначенные изменения выполнены отдельным разрешённым escalation. Производственный код и заглушки не добавлены. Добавлены 20 самостоятельных test cases; scoped rustfmt нового файла и lib.rs с skip_children=true PASS (exit 0), git diff --check PASS (exit 0). Точный diff lib.rs содержит только две test-подключающие строки; production-модуля/экспортов нет.

Фактический targeted argv/env — ровно команда из «Проверки», cwd `/home/puflik/src/Plinth-journal-returned-preview/core`, полный вывод `/tmp/plinth-journal-returned-preview-red.log`, exit 101. Скомпилированы текущие plinth-types/library/providers/sync/ffi из назначенного worktree с разрешённым кэшем; единственная диагностика E0432 в строке 12 нового файла: нет четырёх контрактных root exports ReturnedJournalFile/Input/Preview/Summary. Других ошибок нет; runtime не запускался. Новый API ещё отсутствует, этот RED не проверяет поведение и требует runtime после реализации. Полный FFI не повторялся до кода согласно назначению; baseline 270/1 остаётся внешним измерением координатора.

SHA-256 нового protected файла: `7acb844abf607109294f495004700c43749e78c566086326c28a8c80a013de5e`. Первый локальный test-only коммит `8c7da55b0e7249afa4aec319178ad74327a8a59a`; полный SHA закреплён следующим отдельным docs-only коммитом без изменения тестов или lib.rs. Push выполняет координатор; планировщик не пушит и не запускает release. Проверки Clippy/full FFI/Android/CI сейчас не запускались: production отсутствует, targeted заведомо compilation RED. До выполнения Astra max реализации нет.

## Отчёт исполнителя

Фактически `gpt-6.1-sol`, effort `high`. Допуск Astra max по `ee4fd539beabe470dd8269f0084306af48c062b4` прочитан в `../Plinth/docs/work/journal-preview-pre-20261230.md`; исходная ветка чистая. Окна координатора 86%/28%, постоянное разрешение Sol; подагенты не запускались. Правила и назначенные файлы прочитаны, graphify/CODEX уже проверены координатором, граф отстал.

Реализация добавляет только чистый UniFFI объект и четыре экспорта. Исходный input перемещается без копирования и хранится приватно; до проверки формы выполняются checked sums bytes/UTF-8 строк и все лимиты. Inspect/recheck вызывают strict inspector без fallback; причины каждой категории различимы. Recheck сравнивает source_id, состав и все исходные bytes по именам, не меняет предложение. Дисковых/API Core вызовов нет. Защищённые тесты не изменены. После scoped fmt preview blob `3735a88e2511cecf1a0792281eb2ef02dc191470`, lib.rs blob `4c7a755a87a508e9acf5e85a88e0df07e03f25ed`; координатору переданы до проверок. Targeted runtime: 20 PASS, 0 FAIL, 0 ignored, exit 0, `/tmp/plinth-preview-targeted.log`; текущий plinth-ffi скомпилирован за 17.01s, runtime 0.42s, общий target только cache. Точный argv: `cargo +1.98.1 test --locked --offline -p plinth-ffi --lib returned_journal_preview_tests -- --test-threads=1`; cwd `core`, env `CARGO_TARGET_DIR=/home/puflik/src/Plinth-journal-ffi-expectations/core/target CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=2`. Scoped rustfmt обоих preview файлов и lib.rs skip_children=true PASS; git diff --check PASS; точный byte guard lib.rs, пустой protected diff к 8c7da55 и allowlist PASS. Старые anchors не изменены, поскольку ни один старый файл вне разрешённых добавлений lib.rs не изменён. Полный FFI: `cargo +1.98.1 test --locked --offline -p plinth-ffi --lib -- --test-threads=1` с теми же cwd/env, `/tmp/plinth-preview-full.log`, exit 101: 290 PASS/1 прежний M110 FAIL/0 ignored, runtime 40.53s, build cache reuse 0.13s. По regex полного лога сопоставлены все 271 прежние имена и исходы с `/tmp/plinth-journal-damage-sol-ffi.log`: строго совпадают; ровно 20 добавочных preview GREEN. Единственный FAIL `startup_preflight_tests::m110_returned_snapshot_and_tail_without_sql_or_device_requires_choice_twice` с теми же двумя успешными Core::open и новыми device/library.db. Это известный RED, не 291/291 и не новая регрессия; исправление M110 вне задачи. Clippy `cargo +1.98.1 clippy --locked --offline -p plinth-ffi --all-targets -- -D warnings` с теми же cwd/env PASS, exit 0, `/tmp/plinth-preview-clippy.log`, 8.54s; проверены текущие worktree crates, общий target только cache. Scoped rustfmt команды фактически выполнены из корня с префиксом `core/`: `rustfmt +1.98.1 --edition 2024 --check core/ffi/src/returned_journal_preview.rs core/ffi/src/returned_journal_preview_tests.rs` и `rustfmt +1.98.1 --edition 2024 --config skip_children=true --check core/ffi/src/lib.rs`, обе exit 0. Применён исходный guard задания к полной опоре 8c7da55; protected test bytes неизменны. Финальный diff/check и список allowlist повторно проверяются непосредственно перед локальным коммитом. Ремонтных попыток не было: все новые проверки GREEN, единственный полный RED — прежний M110.

Локальный коммит только в `work/journal-returned-preview`, без push/merge/rebase/release. Production blobs после fmt неизменны. Android/backup/CI и независимое Astra max ревью после кода исполнителем не выполнялись; они не заявляются зелёными. Следующий шаг координатора — обязательное независимое Astra max ревью реализации/данных; M110 остаётся открытым, recovery не разрешён.

## Ревью

_Astra max до реализации и после неё обязательны, пока не выполнены._
