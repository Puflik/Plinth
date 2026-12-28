# journal-ffi-schema-tests — защищённый корпус схем и WAL

> Планировщик готовит только план, изготовитель и защищённые тесты.

- **Ветка:** `work/journal-ffi-schema-tests` · **Ворктри:** `/home/puflik/src/Plinth-journal-ffi-schema-tests`
- **Основа:** `work/journal-startup-guard` на `746a90104a5b116ddb4e61fdf7b57d5fc61a1fd6` · **Коммит тестов:** `ea7638f5498d93cf0e8aafa2a1809a0d59fc40ec` (первый в ветке).
- **Откуда:** решение Astra `journal-ffi-schema-decision-20261228.md`, основной клон, 122 строки.
- **Данные пользователя:** да; синтетические пары SQLite/журнал, миграции, WAL.
- **Исследование и ревью:** `gpt-6-astra`, `max`.
- **Планировщик:** запланирован и фактически `gpt-6.1-sol`, `xhigh`.
- **Исполнитель:** не назначен; production запрещён этим этапом.
- **План до реализации:** требуется отдельное Astra max ревью; этот этап не разрешает подключение барьера к Core::open.

## Цель

Защитить настоящий Core::open на согласованных схемах 1–4 и двух актуальных WAL, независимо подтвердив все поля восьми доменов и неизменность источников при отказе.

## Контекст

Прочитаны AGENTS.md, docs/work/README.md, AGENT_ROLES.md, TEMPLATE.md, CODEX.md:35–55, решение Astra целиком и два документа об исходном FFI/эксперименте. `graphify query` выполнен первым; граф отстаёт, API сверяются с worktree.

## Решение

Статический синтетический корпус, воспроизводимый Rust/SQL изготовитель, отдельный SQL-оракул library, внутренние FFI-тесты без новых зависимостей. Все ожидания задаются независимо от инспекторов, catch_up и восстановительной проекции. Подмена меняет только liked Y, сохраняя journal_id/seq. Актуальный WAL снимается при живом соединении без SHM; main-only и DB+WAL обязаны различаться.

## Инварианты

- Исходные fixtures v1–4 только читаются и копируются.
- Восемь доменов непусты; полные строки, NULL, REAL, timestamps, порядок и счётчики проверяются.
- Здоровая пара дважды открывается без восстановления, с ожидаемыми launches, схемой и метками.
- Подмена дважды возвращает точный Unavailable: «Требуется выбрать копию для восстановления библиотеки.»
- После каждого отказа сохраняются все байты и инвентарь; исключён только корневой lock.
- Ни production, ни прежние тесты, зависимости и их подключения не меняются.

## Файлы

**Менять:** только этот файл, `core/ffi/src/startup_schema_pairs_tests.rs`, `core/ffi/src/startup_schema_pairs_fixture.rs`, новые cfg(test) mod в `core/ffi/src/lib.rs`, `core/ffi/tests/fixtures/startup_schema_pairs/**`, `core/library/tests/startup_schema_pair_corpus.rs`, `core/library/examples/make_startup_schema_pairs.rs`, `tools/journal_ffi_fixture_seed.rs`, `tools/make_startup_schema_pairs.sh`.

**Не трогать:** всё остальное, включая production, Cargo.toml/lock, прежние тесты/fixtures и общую документацию.

**Защищённые тесты:** оба новых FFI-файла, два новых подключения mod, новый library SQL-тест, изготовители и весь новый корпус/manifest из первого коммита; прежние baseline сохраняются.

## Тесты (написаны в коммите тестов)

Library (3 GREEN): `all_versions_have_complete_typed_projection_and_original_catalog`, `each_tampered_pair_has_exactly_one_changed_sql_field`, `committed_wal_changes_main_only_in_both_directions`. SQL открывает только новые временные копии, до Core доказывает версии/целостность/FK, точную схему и перечень таблиц, все поля с типами, сохранённый каталог и launches, метки, ровно liked Y 0→1; main-only immutable и DB+WAL дают противоположные liked при одинаковых остальных доменах.

FFI (11): `journal_snapshot_and_tail_match_handwritten_recipe` — GREEN, полные JournalState для snapshot отдельно и snapshot+tail, все десять копий и одинаковые device/snapshot/tail; `{v1,v2,v3,v4}_healthy_opens_twice` и `committed_wal_healthy_opens_twice` — 5 GREEN (10 реальных открытий), полные восемь доменов через Core::with, схема=4, launches=1+номер попытки, метки неизменны, флаги восстановления выключены, device/snapshot/tail побайтово сохранены; `{v1,v2,v3,v4}_tampered_refuses_twice` и `committed_wal_tampered_refuses_twice` — 5 runtime-RED (10 вызовов), точный Unavailable и полная рекурсивная опись/байты после каждого вызова, исключён только корневой файл lock. В нынешней основе catch_up принимает совпавшую метку, поэтому каждый из десяти вызовов вернул Ok(Core); DB изменилась, WAL был перенесён/удалён, v1–3 мигрировали с backup. Проверка не останавливается после первой неправильной попытки.

## Проверки

Все команды Cargo запускаются из `core/` назначенного worktree:

```bash
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
cargo +1.98.1 test --locked --offline -p plinth-library --test startup_schema_pair_corpus
cargo +1.98.1 test --locked --offline -p plinth-ffi --lib startup_schema_pairs_tests -- --nocapture
cargo +1.98.1 clippy --locked --offline -p plinth-library --test startup_schema_pair_corpus --example make_startup_schema_pairs -- -D warnings
cargo +1.98.1 clippy --locked --offline -p plinth-ffi --lib --tests -- -D warnings
cargo +1.98.1 fmt --all -- --check
```

Из корня worktree:

```bash
bash -n tools/make_startup_schema_pairs.sh
rustfmt +1.98.1 --edition 2024 --check tools/journal_ffi_fixture_seed.rs
git diff --check
# Изготовитель всегда требует новый каталог; существующий корпус не перезаписывает.
bash tools/make_startup_schema_pairs.sh /absolute/path/to/NEW_OUTPUT
```

Второй test намеренно возвращает 101 на этой основе: 6 GREEN/5 runtime-RED; ожидается ровно список подмен ниже, а не compilation-RED или новые падения контролей. Остальные команды возвращают 0. Файлы сборки не копировались, использовался собственный `core/target`.

## Готово, когда

Все независимые предусловия и здоровые контроли GREEN на основе; подмены дают содержательный runtime-RED; нет compilation-RED/ignore/пропусков; первый коммит закрепляет защиту, SHA внесён отдельной записью отчёта. Push согласуется с координатором.

## Остановиться и написать, если

Нужен файл вне допуска, неясен контракт, невозможен независимый оракул или проверки повторно падают после единственной коррекции. Production не реализовывать. До исполнителя обязательно Astra max ревью.

## Отчёт исполнителя

- 2026-12-28: Sol xhigh начал подготовку; основа/ветка/worktree подтверждены, worktree чистый. По передаче координатора окна 6%/1%. Системный stable — 1.96.0; установлен 1.98.1, все сборки будут явно через +1.98.1. Свободно 14 GiB; каталоги сборок не копируются. Не один в рабочей среде, чужие изменения не затрагиваются.

## Ревью

Требуется независимый Astra max; не выполнено планировщиком.

### Исходный прогон и уточнение изготовителя

- Изготовитель сначала не нашёл зависимости driver: -L указывал корень target; единственная коррекция выбрала deps по точному sync-артефакту, повтор успешен.
- SQL-контроли 3/3 GREEN; FFI 6 GREEN, 5 ожидаемых runtime-RED, 0 ignore. Все новые модули собраны; прежние 237 тестов отфильтрованы.
- Координатор обнаружил побочные SHM/нулевые WAL в обычных healthy-парах от read-only чтения launches; SQL-содержимое корректно, но корпус загрязнён. Чтение заменено immutable; добавлено SQL-предусловие отсутствия sidecars, корпус воспроизводится в новом каталоге.

### Окончательный результат подготовки

- Фактически `gpt-6.1-sol`, `xhigh`, без замены и подагентов; production не реализован. Решение Astra в main: `e1ed5ba818c28277210a159a97702845d8fd03c2`; основа тестов остаётся `746a90104a5b116ddb4e61fdf7b57d5fc61a1fd6`.
- Изготовление после immutable-коррекции успешно: 8 обычных пар без WAL/SHM и 2 пары DB+committed WAL без SHM; общий seed journal_id=`-7529099602987799150`, seq=`2`, исходные launches всех v1–4=`1`. Все значения и SHA-256 исходных v1–4 сохранены в корпусе. build-artifacts.txt использует ${REPO}/${STAGE}/${OUTPUT} вместо машинных префиксов, сохраняя точные имена rlib из Cargo JSON.
- Повторяемость проверена независимым Python/sqlite3 чтением только временных копий двух изготовлений: все строки всех таблиц с типами, версия и seq совпали у 10/10 пар; исключён только заведомо случайный journal_id, изменившийся с `-6393802225603765126` на `-7529099602987799150`. expected-rows.txt совпал побайтово. Снимки CRDT между изготовлениями не обязаны совпадать, внутри корпуса одинаковы.
- На окончательном корпусе свежий SQL-прогон: 3 passed/0 failed/0 ignored (0,05 с); свежий FFI: 6 passed/5 failed/0 ignored, 237 прежних тестов filtered (0,13 с). Это запрошенный исходный runtime-RED; после него исправлений production не делалось. Все 10 попыток подмен вернули Ok(Core), а полный контроль байтов показал изменение DB; WAL-подмена теряет WAL, схемы 1–3 мигрируют и создают backup.
- Строгий Clippy новых library test/example и FFI lib/tests — GREEN; cargo fmt workspace — GREEN; bash -n, rustfmt driver, git diff --check — проверены отдельно. Прежние тесты, зависимости, исходные fixtures и прежние подключения не изменены; полный workspace не запускался, поскольку production и зависимости не менялись. CI и Astra max ревью ещё не выполнены, барьер не подключён, push ждёт координации.
- Логи свежих прогонов: `/tmp/plinth-schema-sql-clean.log`, `/tmp/plinth-schema-ffi-clean.log`, `/tmp/plinth-schema-clippy-library.log`, `/tmp/plinth-schema-clippy-ffi.log`; изготовление `/tmp/plinth-schema-manufacture-clean.log`. Они не входят в защиту и могут исчезнуть; результаты выше самодостаточны.

### Опорный коммит

Первый коммит защиты: `ea7638f5498d93cf0e8aafa2a1809a0d59fc40ec`; содержит 56 разрешённых файлов: задача, 2 новых FFI-модуля, 4 строки cfg(test) mod в lib.rs, 48 файлов корпуса, SQL-тест/example и 2 изготовителя. Исполнитель не меняет ни один защищённый файл относительно этого SHA. Этот отчёт фиксирует SHA отдельным документационным коммитом; тесты и корпус после baseline не правились. Push пока не выполнялся.
