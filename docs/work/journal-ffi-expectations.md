# journal-ffi-expectations — разведение 49 прежних FFI-сценариев

## Назначение Sol high, остановка при повреждённом снимке, 2026-12-30

- Координатор закрепляет допуск Astra max по `journal-snapshot-pre-20261230.md` из основного клона. Основа `1e4406dd63460babf99223c71cad8088366b438f`. Менять только production-часть `core/ffi/src/session.rs` и блок отчёта ниже. План, прочий код и тесты не менять.
- Защищены все прежние опоры и `426bbc4ad2579a73fbf757bfa5b9c133293163b2` целиком в трёх файлах тестов r1_4, api/r9e, api/r9f и от cfg(test) mod tests до конца session.rs, включая добавленные частные проверки. Исходный запуск `/tmp/plinth-hp-fix-sol/a-red.log`, в [GitHub Actions](https://github.com/Puflik/Plinth/actions/runs/52680109292/job/163031867217) все 271 исход совпали. Из 249/22 ожидаем 270/1, меняются только 16 новых отказов и пять прежних случаев повреждения снимка. M110 остаётся. Слияние и выпуск запрещены.

1. Сохранить последовательность `root-lock → .damaged guard → существующая полная startup-классификация → device/Database::open/open_journal`. Новый отказ находится внутри уже существующей классификации `refuse_equal_mark_conflict` (`session.rs:271–434`), после проверки неизменности capture и обработки типизированных ошибок, до выхода к любой записи исходных device/SQLite/journal/pending. Использовать уже захваченные bytes, без повторного чтения файла или вызова path-based `damaged_snapshot` как нового probe.
2. Узкое расширение имеющегося `snapshot_inspected`: когда **snapshot существует** (`Some`, включая файл длины ноль) и полная проверка `snapshot+tail` дала `Malformed` либо `Incomplete`, отдельно проверить эти же bytes snapshot существующим `inspect_journal` с `tail=None`. Убрать только зависимость этого дополнительного чтения в памяти от `sql_has_history`: оно требуется также при отсутствующей/повреждённой SQL, пустой mark и отсутствии device/tail. Отсутствие snapshot не приравнивать к повреждённому файлу.
3. Различать результат snapshot-only проверки: `Malformed/Incomplete` при указанном условии — точный A `Unavailable("Невозможно определить актуальные данные библиотеки. Доступные исходные файлы сохранены.")`; `Unsupported/ResourceLimit` — прежние типизированные Storage-отказы; `Ok` продолжает прежние ветви. Полный корректный журнал не отвергать из-за новой безусловной проверки отдельного снимка: частичные CRDT-зависимости могут разрешаться хвостом, поэтому прежнее условие неуспеха полного inspect сохраняется.
4. Сохранить все приоритеты: lock и существующая `.damaged`-ветвь; ошибки пути/типа/доступа/device/capture; SQLite `Unsupported/Access/ResourceLimit`; journal `Unsupported/ResourceLimit`; только затем новый A. В частности, повреждённый snapshot вместе с newer SQL или неправильным device остаётся Storage. Future snapshot остаётся Storage/E04. Read/access/validation/cleanup failure никогда не превращать в отсутствие файла, допустимую порчу или разрешение repair.
5. Не удалять и не сокращать прежние отказы на missing/damaged SQL при истории, sql_has_history с отсутствующим snapshot, подтверждённый конфликт marks/проекций и прочие принятые проверки. Положительный/отсутствующий snapshot не даёт нового раннего Ok. Не менять recovery/start_over/rebuild/renew/pending и служебный retention. В документации `Core::open` в разрешённом production-префиксе уточнить отказ на повреждённый snapshot, не обещая уже доступный recovery.

Это дополнительный отказ на установленную порчу/неполноту существующего снимка, а не общий `open_guarded`. Условия M110 — корректный returned journal при отсутствии SQL/device — остаются отдельным незавершённым сценарием; их oracle и E49 не менять.

Исполнитель проверяет полную FFI поимённо и без ignored, workspace fmt и Clippy с -D warnings, git diff --check, неизменность всех опор. Команды и лимит попыток прежние. Координатор проверяет Linux, Android, публикацию ветки и CI. Затем Astra max проверяет реализацию.

### Отчёт Sol по отказу на повреждённый снимок

- Фактические модель/effort: `gpt-6.1-sol`, `high`; production-исполнитель. Основа `95668888dc9a0f54a3fe141506f77eacc17786e2`; допуск Astra max и baseline 249/22 переданы координатором.
- В `refuse_equal_mark_conflict` дополнительный snapshot-only inspect использует только capture и сохраняет условие полного Malformed/Incomplete; зависимость от SQL history снята. Malformed/Incomplete существующего snapshot возвращает точный A после capture validation и типизированных SQL/journal отказов. Missing/Ok snapshot сохраняют прежние ветви; документация `Core::open` уточнена.
- Полная FFI: `CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=2 cargo +1.98.1 test --locked --offline -p plinth-ffi --lib -- --test-threads=1` из `core`, exit 101, 97.81s runtime, **270 PASS / 1 FAIL / 0 ignored**. Единственный прежний FAIL — M110; все 271 поимённых исхода совпали с `/tmp/plinth-journal-damage-2N98Spl9/code.txt`. От baseline 249/22 ровно 21 FAILED → ok: 16 новых A и пять прежних повреждений snapshot, остальные 250 исходов сохранены. Лог `/tmp/plinth-journal-damage-sol-ffi.log`, сверка `/tmp/plinth-journal-damage-sol-comparison.json`.
- Workspace `cargo +1.98.1 fmt --all -- --check` и `cargo +1.98.1 clippy --workspace --all-targets --locked -- -D warnings` с теми же тремя env: exit 0; Clippy 16.68s, `/tmp/plinth-journal-damage-sol-clippy.log`. `git diff --check` PASS. После первоначального fmt blob session `ab71ba643483acfab1606cc189ac7ae03febc980`; production после проверок не менялся.
- Защита PASS: три полных тестовых файла и весь cfg(test) session побайтово на `426bbc4ad2579a73fbf757bfa5b9c133293163b2`, SHA256 test-модуля `31210dd6800af6306f0f38abc7cd90ba0c57236012fa2a9a224274b04da19f14`; все 11 исторических SHA-групп и подключения прежние. Исторический остаток задания и все E сохранены. Доказательства `/tmp/plinth-journal-damage-sol-protection.json`, `/tmp/plinth-journal-damage-sol-historical.json`.
- Только production session и этот верхний отчёт; временные Kotlin-каталоги не изменялись. Android/Linux/CI и push выполняет координатор; независимое Astra max ревью ещё требуется. Граф отстаёт. Production-коррекций после первой реализации не потребовалось; исправлены только путь начального edit-скрипта и проверочная формула отчёта, ранняя сверка лога повторена после завершения FFI. Локальный коммит ниже по Git; слияние, rebase и release не выполнялись.

## Новое назначение: исправить H/P и завершить 16 A, 2026-12-30

- **Ветка/worktree:** `work/journal-ffi-expectations`, `/home/puflik/src/Plinth-journal-ffi-expectations`; **основа:** `18844babfde993f7fcf9708a9afcbd1749747ba5`.
- **Фактические локальные коммиты:** исправленные H/P `e1e93480aa30eaa4aa9a0dafe9cc5ca4f1ae22c7`; **новый защищённый SHA тестов:** `426bbc4ad2579a73fbf757bfa5b9c133293163b2`; полная опора добавляется к прежним, не заменяя их.
- **Планировщик, назначенный и фактический:** `gpt-6.1-sol`, `xhigh`; лимиты проверены координатором, 5%/1%; граф отстаёт, CODEX/AGENTS/README/AGENT_ROLES/TEMPLATE прочитаны; подагентов нет.
- **Цель/решение:** отдельное новое назначение разрешает исправить только ошибочные новые E11/E12 ожидания из остановленного пакета ниже: retained=1 с точными последними damaged bytes и две независимые неизменные пользовательские mirrors; паспорт возвращает catalog ID к `kino_z`, полная пользовательская проекция неизменна, ID/like проверяются после повторного restore/reopen. Ненужный новый `Projection::relinked` удалить.
- **Менять:** только это задание, `core/ffi/src/r1_4_tests.rs`, `core/ffi/src/api/r9e_tests.rs`, `core/ffi/src/api/r9f_tests.rs`; дополнительно разрешены ровно пять новых clone_on_copy без изменения семантики по фактическому CI. `session.rs` целиком защищён на основе 18844ba; весь production и прочие файлы запрещены.
- **Порядок/инварианты:** сначала полный свежий поимённый 271=265/6, прежние 254 исхода и все 17 H/P GREEN, старые имена/assertions неизменны; локальный commit H/P. Только затем 16 A по точным именам исторической матрицы E01–03/E05–06/E09–13/E15–20, E04/E14 KEEP, прежние 17 H/P неизменны и предметные assertions сохранены; две попытки A и полная inventory, E11 два независимых поколения. Исторические 65 строк E не меняются.
- **Проверки:** полная команда ниже с `--locked --offline`, scoped rustfmt `skip_children=true`, `git diff --check`, workspace Clippy `--all-targets --locked -- -D warnings`, поимённый итог 271=249/22; побайтовые защиты/production/старые session. Логи только `/tmp/plinth-hp-fix-sol`, target не копировать; лимит попыток прежний.
- **Готовность/защита:** отдельный локальный commit исправленных H/P, затем отдельный commit защиты, затем docs-коммит фактического полного SHA; push только координатор. До production обязательно независимое Astra max ревью плана и защиты; текущая работа production не разрешает.

### Отчёт нового назначения по ходу

- Исходные HEAD/ветка чистые и совпадают с назначением; новые ожидания E11/E12 исправляются по точному разбору остановки, прежние тесты пока не заменяются; остальные агенты/основной клон не затрагиваются.

- Исправленные H/P проверены свежим полным runtime **271=265 PASS/6 FAIL**, все **17/17 H/P GREEN**, оба `seeded` подслучая достигнуты; `/tmp/plinth-hp-fix-sol/hp-green.log`, поимённая сверка `/tmp/plinth-hp-fix-sol/hp-green-comparison.json`: `old_changes={}`, все прежние 254 имени/исхода совпали с `/tmp/plinth-e44-code-sol/ffi.log`. Все старые test-функции в трёх файлах и весь `session.rs` побайтово прежние. E11 держит одну последнюю damaged-копию с точными bytes и оба разных mirror name/content после повторов/reopen; E12 полная projection прежняя, catalog ID=`kino_z`, его like и Queen=None проверены после restore/repeat/двух reopen. Удалён только новый ошибочный `relinked`, сняты пять разрешённых clone_on_copy. Scoped rustfmt и diff-check прошли.
- Полная команда из `core`: `CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 cargo +1.98.1 test --locked --offline -p plinth-ffi --lib -- --test-threads=1 > /tmp/plinth-hp-fix-sol/hp-green.log 2>&1`; рабочий соседний worktree доступен записи через sandbox escalation. Первый запуск без escalation остановился до компиляции на read-only `.cargo-build-lock`; его не считать runtime/попыткой исправления тестов. Подтверждение H/P разрешает следующую замену 16 A, production по-прежнему запрещён.

- После доказанных 17/17 H/P GREEN и локального коммита `e1e93480aa30eaa4aa9a0dafe9cc5ca4f1ae22c7` заменены только 16 разрешённых прежних имён точными A из матрицы; E11 собирает ошибки обоих независимых поколений после всех четырёх попыток. E04/E14 KEEP усилены согласно матрице с сохранением прежних assertions; прежние 17 H/P и session не менялись. Запускается полный RED baseline; ожидаются ровно 16 новых runtime RED и шесть прежних.

- Финальный свежий полный runtime после замены: **271=249 PASS/22 FAIL/0 ignored**, exit **101**, 35,84 s; `/tmp/plinth-hp-fix-sol/a-red.log`. Новые **16/16 A runtime RED** по точным именам матрицы, все **17/17 H/P GREEN**, E04/E14 KEEP GREEN; остальные **238** прежних имён/исходов неизменны, включая ровно шесть исходных RED и M110. Старые 16 имён удалены только после доказанного H/P GREEN; новых незапланированных имён нет. Поимённый доказательный отчёт `/tmp/plinth-hp-fix-sol/final-comparison.json`, исходная полная сверка `/tmp/plinth-hp-fix-sol/a-red-comparison.json`.
- Все **34** попытки нового A достигнуты: 15×2 и два независимых поколения E11×2. В каждой исходный production ошибочно вернул `Ok(Core)`, Core закрыт, `inventory_exact=false`; итоговое assertion выполняется после обеих попыток, для E11 после всех четырёх. Лог E11 содержит `generation 1 open #1/#2` и `generation 2 open #1/#2`; второе поколение подготовлено самостоятельной завершённой H-сменой до второй порчи и не зависит от ошибочного успешного открытия первого A. Полная опись замечает изменения SQL/device/snapshot/tail/aside, включая pruning старого aside второго поколения, и сохраняет исходные saved mirrors/blocker как часть точного сравнения; нельзя считать observed Ok либо изменение inventory приемлемым A.
- **Новая защита:** три полных файла `core/ffi/src/r1_4_tests.rs`, `core/ffi/src/api/r9e_tests.rs`, `core/ffi/src/api/r9f_tests.rs` от фактического коммита `426bbc4ad2579a73fbf757bfa5b9c133293163b2`; весь cfg(test) session, включая три добавления E13/E19/E20, остаётся неизменным, production session в этой работе не менялся. Полный SHA закреплён этим отдельным docs-коммитом; будущему production-исполнителю запрещено менять эти тесты или их helpers.
- Побайтовая проверка `/tmp/plinth-hp-fix-sol/protection.json`: все **14** публичных H/P-тел равны H/P-коммиту, весь `session.rs` равен `18844babfde993f7fcf9708a9afcbd1749747ba5` (три private H/P также прежние), все остальные tracked-файлы вне явного allowlist неизменны; **65 исторических строк E** побайтово прежние. `/tmp/plinth-hp-fix-sol/historical-protection.json` подтверждает пустые diff **11 полных SHA-групп**, прежние cfg(test) подключения и старые session/online_api test-модули; таблица старых опор не переписана. E04 сохраняет каждое старое Storage/snapshot/device/aside assertion и добавляет две полные inventory; E14 сохраняет pending=false и добавляет обычный report/два reopen/проекцию. Предметные old assertions остальных 16 сохранены в неизменных принятых H/P; заменены именно автоматические повреждённые startup-исходы.
- Свежие проверки: `rustfmt +1.98.1 --check --edition 2024 --config skip_children=true core/ffi/src/r1_4_tests.rs core/ffi/src/api/r9e_tests.rs core/ffi/src/api/r9f_tests.rs core/ffi/src/session.rs` и `git diff --check` PASS. Из `core`: `CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 cargo +1.98.1 clippy --workspace --all-targets --locked --offline -- -D warnings > /tmp/plinth-hp-fix-sol/clippy.log 2>&1` — **exit 0**, 5,28 s; предупреждения/тесты не подавлялись. Полная RED-команда идентична H/P-команде, лог меняется на `a-red.log`. Защиты и поимённые проверки повторены после окончания runtime/Clippy; scratch-скрипты/логи только `/tmp/plinth-hp-fix-sol` (~188 KiB), target не копировался.
- Работа test-only завершена, production/нижние алгоритмы/API/зависимости/main/merge/rebase/push/release не тронуты; после первого успешного H/P и ожидаемого A RED корректировки тестов по результату не понадобились. Последующий narrow damaged-snapshot guard остаётся только планом ниже: **нужен независимый Astra max по фактическому защищённому SHA до любого production**; этот отчёт не является независимым ревью и не допускает merge/release при оставшихся RED. Push выполняет координатор.

## Следующее назначение: оставшиеся 16 A и отказ повреждённому snapshot, 2026-12-30

**STOP, промежуточный пакет H/P, не защищённая опора и не допуск production.** После compile-корректировки два новых runtime H остаются RED; по лимиту попыток и прямому указанию координатора работа останавливается с отдельным локальным коммитом. Все 16 прежних имён сохранены; A ещё не написаны/не проверены, замен и нового protected SHA нет. Исправление E11/E12 — только отдельным последующим назначением.

- **Ветка:** `work/journal-ffi-expectations`; **ворктри:** `/home/puflik/src/Plinth-journal-ffi-expectations`.
- **Основа:** `e22583531d3bf9fbe5deeddd712a56653f5541e0`; **новый защищённый SHA:** будет закреплён отдельным docs-коммитом после фактического коммита тестов.
- **Откуда:** Astra max, `journal-e48-review-20261229.md:33` и `journal-m102-review-20261229.md:30` основного клона; назначение координатора объединяет E01–E03/E05–E06/E09–E13/E15–E20, E04/E14 KEEP.
- **Данные пользователя:** да, журнал/восстановление; **исследование/план до production/итоговое ревью:** `gpt-6-astra`, `max`.
- **Планировщик, назначенный и фактический профиль:** `gpt-6.1-sol`, `xhigh`; окна перед запуском проверены координатором, 74%/12%, действует постоянное разрешение Sol.
- **Исполнитель production:** будущее отдельное назначение `gpt-6.1-sol`, `high`, только после Astra max; текущему планировщику production запрещён.

### Цель и контекст пакета

Развести 16 прежних автоматических startup-ремонтов на точные A и самостоятельные здоровые H/P без потери предметных assertions. Прочитаны AGENTS/README/AGENT_ROLES/TEMPLATE и точечный контекст CODEX; граф проверен координатором и отстаёт. Матрица и 65 исторических строк E сохраняются; M110/E49 не затрагиваются.

### Решение и инварианты пакета

Общие новые test-only helpers находятся только в `r1_4_tests.rs`. A снимает полную опись после fault/закрытия writer, затем делает две попытки Core::open; даже ошибочный Ok закрывается и вторая попытка выполняется. После каждой попытки проверяются буквальный Unavailable/AMBIGUOUS и исходные пути/типы/bytes/пустые каталоги/sidecar, кроме обычного корневого lock; symlink не разыменовываются. Никаких lower opens/repair после fault на A.

H отдельно завершает существующие lower start_over/rebuild и, при необходимости, relink с валидной SQL/device, затем два обычных открытия O; повреждённый A не исправляется. P задаёт b"1" явно на здоровом закрытом Core. Private mark_restore_pending/renew_device проверяются дополнительными тестами только в session::tests. Все H/P должны быть GREEN до удаления соответствующих прежних имён. Литералы прежних глобальных равенств сохраняются в самостоятельном подслучае без соседей; второй подслучай содержит точную полную проекцию восьми нетривиальных доменов, включая users/counters, дубли/позиции entries. Mirrors сохраняют name/content, повтор API и reopen сохраняют точную ожидаемую проекцию. Автоматические startup-флаги заменяются A, H/P честно требуют O.

### Файлы и защита пакета

**Менять:** это задание; `core/ffi/src/r1_4_tests.rs`, `core/ffi/src/api/r9e_tests.rs`, `core/ffi/src/api/r9f_tests.rs`; в `core/ffi/src/session.rs` только добавления новых E13/E19/E20 private tests в существующий cfg(test) tests. **Не трогать:** старые session tests и весь production, lib.rs/подключения, зависимости, все остальные protected tests, исторические строки E, M110/E49, общую документацию/main/release. Работа локальная, push выполняет координатор.

**Новая защита:** три полных тестовых файла и добавленные private tests session от нового фактического полного SHA; для production-исполнителя любые их изменения запрещены. Прежние опоры из таблицы ниже продолжают действовать; новая опора их не заменяет.

### Тесты, baseline и проверки пакета

Точные 16 A и соответствующие H/P берутся из неизменной индивидуальной матрицы ниже. E11 A проверяет два независимых поколения, каждое дважды; второе строится самостоятельной первой завершённой H-сменой. E13 private renewal возвращает целое новое UUID, совпадающее с device, без tmp и используется явной H-подготовкой. E19 writer проверяет bytes/path/tmp; E20 повторяет неудачный private writer при целиком сохранённом directory-blocker и доступных чтениях.

Свежая предшествующая опора полного FFI: `/tmp/plinth-e44-code-sol/ffi.log`, 248 PASS/6 FAIL; до изменения сверить имена. Новые runtime A ожидаемо RED на исходном production, все новые H/P и E04/E14 GREEN. Проверки из `core`: `CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 cargo +1.98.1 test --locked --offline -p plinth-ffi --lib -- --test-threads=1`; сохранить полные логи отдельно в `/tmp`, сравнить поимённо до/после. Scoped rustfmt с `skip_children=true` и `git diff --check`; production/старые session/прочие опоры проверять побайтово.

### Узкое последующее production-назначение, требует Astra max

После принятия защиты Astra max отдельно допускает только дополнительный безопасный отказ на реально повреждённый существующий snapshot. Allowlist исполнителя: production-часть `core/ffi/src/session.rs` и только «Отчёт исполнителя» этого задания; тесты/API/lower алгоритмы/зависимости неизменны. После успешного root-lock и прежних ранних guards, до device/Database::open/Journal::open/start_over/rebuild/pending, использовать существующую read-only классификацию snapshot; доказанная порча даёт точный A/AMBIGUOUS без записи в исходники. Два повтора сохраняют полную опись. Newer snapshot сохраняет прежний Storage oracle E04; чтение с ошибкой не считать отсутствием/порчей, сохранять существующий Storage/io_error. Отсутствие snapshot, SQL/device и прочие неполные наборы этим узким допуском не объявляются здоровыми и не получают новой recovery-семантики; открытые broader guard/M110 остаются отдельными задачами. Никакого «доступного восстановления» без Core, CHOICE/шести зарезервированных oracle, изменения E49 или объявления полного барьера готовым.

До кода Astra max должна проверить фактический SHA/16 A/все H/P и точную границу этой ветви; текущая запись не разрешает реализацию. После кода нужны адресные 16 A GREEN, прежние H/P/KEEP и защищённые опоры неизменны, полный поимённый FFI без новых RED, scoped fmt/Clippy/diff; остаточные RED и M110 запрещают merge/release. Исполнитель не меняет тесты ради исхода, одна корректировка после неожиданного сбоя, затем стоп/отчёт.

### Готово, остановки и ревью пакета

Один локальный commit защиты, затем отдельный docs-коммит полного SHA; все H/P доказаны GREEN до замены, A имеют runtime RED с обоими повторами и доказательством неизменности/нарушений. При невозможности честного O, расхождении ожидаемых доменов, необходимости production/посторонних файлов или повторном неожиданном провале — остановиться и сообщить координатору. Независимое Astra max до production обязательно.

### Отчёт планировщика пакета по ходу

- Фактический профиль `gpt-6.1-sol`, `xhigh`; ветка/HEAD чистые на назначенной основе, другие агенты могут работать в основном клоне, их файлы не затрагиваются.
- Прочитаны назначенные правила/решения/матрица; начинаю самостоятельные H/P, старые 16 имён пока сохраняются. Логи и временные скрипты будут в `/tmp/plinth-damage-plan-sol`.

- Первый compile H/P выявил три локальные ошибки типов новых тестов (i64 closure, borrow Path, mut Journal) и один неиспользуемый import; единственная корректировка касается только нового test-only кода, production/старые тесты не изменены. Исходный лог сохранён `/tmp/plinth-damage-plan-sol/hp-compile.log`.

- Полный свежий runtime после единственной compile-корректировки: **271 тест, 263 PASS/8 FAIL**, 36,31 s; `/tmp/plinth-damage-plan-sol/hp-before-replacement.log`. Из 17 новых H/P **15 GREEN, 2 RED**. Все 254 прежних имени и исхода побуквенно совпали со свежим baseline `/tmp/plinth-e44-code-sol/ffi.log` (**248/6**); поимённая сверка `/tmp/plinth-damage-plan-sol/comparison.json`, `old_changes={}`. Это не результат после замены A.
- GREEN новые H/P: все пять `r1_4_tests` (E01/E02/E03/E05/E06); `r9e::completed_start_over_does_not_restore_deleted_data_from_a_stale_copy`, `r9e::completed_start_over_copies_keep_deletions_in_both_restore_orders`; все пять r9f H/P (E15–E19); все три новые session private controls (E13/E19/E20). Оба подслучая каждого прошедшего теста (`seeded=false/true`) выполнены; для двух упавших `seeded=true` ещё не достигнут.
- **E11, точная причина остановки:** `api::r9e_tests::two_explicit_start_overs_leave_both_old_mirrors_superseded` падает внутри нового общего `complete_with_device` на дополнительном `kept.len()==previous.len()+1`: фактически 1, ожидалось 2 при второй смене. Это ошибочное новое требование накопления повреждённых снимков: прежний production `core/sync/src/journal/store.rs` определяет `ASIDE_KEPT=[("snapshot.damaged-",1),...]`, поэтому нижняя операция хранит последний damaged snapshot. Прежний E11 проверял **две superseded mirror-копии**, отсутствие news/merged/Road; двух накопленных damaged snapshots он не требовал. Новая helper-проверка и дополнительный итоговый `aside.len()==2` не согласованы с этим действующим контрактом; исходные assertions не менялись. Последующее назначение должно явно проверить bytes нового damaged aside и утверждённую retention-политику, сохранив оба старых mirror name/content, superseded и все прежние предметные assertions; исправление сейчас не выполнено.
- **E12, точная причина остановки:** `api::r9e_tests::completed_start_over_imports_old_passports_without_resurrecting_ratings` достигает прежних assertions `found.news`, `liked=[Кукушка]`, Queen rating=None, merged=1, затем падает на новом `Projection::assert_on`: фактический пользовательский ID остался `kino_z`, ошибочное ожидание `before_restore.relinked(kino_z,new_kino)` назначило новый scan-ID. `core/sync/src/journal/relink.rs:48–84` в этой свободной паре делает `db.rekey_track(free[candidate].track,passport.track)`: каталог возвращается к старому passport-ID, пользовательская проекция не переезжает на новый scan-ID. Будущий независимый oracle должен требовать неизменную полную пользовательскую проекцию и явно `track_at(KINO)==kino_z` после relink, не копировать фактический результат как expected и не ослаблять старый liked/rating/repeat oracle. Исправление сейчас не выполнено.
- Дополнительные runtime-падения являются ошибками новых test-only ожиданий, не доказательством production-регрессии; шесть прежних RED совпали по именам. Их не игнорировали и не объявляли основанием допуска. После второго провала правки остановлены, координатор потребовал промежуточный локальный коммит с разбором; продолжение только новым назначением.
- Проверка исходников: все 27 старых test-функций в четырёх разрешённых файлах побайтово прежние, включая E04/E14 и девять старых session tests; production-префикс и весь прежний session-модуль сохранены, добавления только перед последней скобкой cfg(test). Исторический остаток задания и 65 строк E побайтово сохранены. Изменены ровно пять разрешённых файлов; новые общие helpers только в r1_4_tests, видимость старого test-only aside расширена до pub(crate) для нового H E11. Никаких lib.rs/прочих опор/M110/E49/зависимостей/main/release/push.
- Свежие `rustfmt +1.98.1 --check --edition 2024 --config skip_children=true` для четырёх файлов и `git diff --check` прошли. Clippy, A RED/оба поколения A E11, финальный полный прогон после замены, protected commit/SHA и Astra max ревью **не выполнены**: замена заблокирована H/P. Временные файлы и логи только `/tmp/plinth-damage-plan-sol`; общий target не копировался. Production-план выше остаётся предварительным до завершения и независимого Astra max.

### Отчёт исполнителя production

_Не начат; требуется независимая Astra max приёмка плана и защиты._

### Ревью пакета

_Независимый Astra max: фактический SHA, H/P/KEEP, A дважды, old assertions, источники и узкий production-план._

## Следующее назначение: E44, противоречивая версия SQL, 2026-12-30

- **Ветка/worktree:** `work/journal-ffi-expectations`, `/home/puflik/src/Plinth-journal-ffi-expectations`; **основа:** `320a40f28901c17339331166094204ad29ba0d5c`; **новый коммит тестов:** `86123cc1b6c5e3795c86c6dc76895d07808163f1`; новая опора добавлена, прежние опоры не заменяются.
- **Данные пользователя:** SQLite/журнал/CRDT; **исследование/ревью:** `gpt-6-astra`, `max`; **планировщик, назначенный и фактический:** `gpt-6.1-sol`, `xhigh`; **исполнитель затем:** `gpt-6.1-sol`, `high`, узкое изменение Rust; без подагентов.
- **Источник решения:** `docs/work/journal-loss-post-20261230.md`, строки 54–68 в основном worktree; **план до реализации:** отдельное Astra max ещё обязательно, этот план сам по себе не разрешает исполнение.

### Цель, контекст и решение E44

Сохранить настоящие законченные схемы 1–4 и выдавать точный `ProbeError::Malformed`, когда заявленный номер противоречит известному объекту последующей app-миграции. Читать `startup_probe.rs:219–310`, m0002/m0003/m0004 и новый отдельный test-файл; остальной исторический документ не расширяет это назначение.

Оставить существующую проверку обязательных объектов. В её пределах запретить наличие собственных объектов будущей для заявленного номера миграции: при `<2` — таблицы `scan_file`; при `<3` — `track/album.title_sort`, `track/album.artist_sort`, `artist.name_sort`, `scan_file.folder`; при `<4` — `track/album.sort_artist_credit`. Наличие каждого такого известного объекта означает Malformed; не запускать миграции. Версию и объекты читать через SQLite-представление приватно скопированной DB/WAL, включая применённый committed WAL, а не только физический заголовок основного файла. Новых публичных API нет.

Не вводить общий запрет посторонних таблиц/колонок/индексов, полный integrity scan, проверку длины, дублирование SQLite в session или blanket-отказ настоящим v1/v2/v3. Эта подготовка не меняет production. После уже выполненных трёх SQL-отказов нижний Malformed должен провести неизменный E44 в точный AMBIGUOUS существующим FFI-путём.

### Инварианты и файлы E44

Сохранить read-only захват, бюджеты, typed Access/Unsupported/ResourceLimit, прежние malformed/incomplete, WAL/SHM, безопасный приватный scratch и cleanup. Повторный probe не меняет переданные DB/WAL/SHM, исходные имена/пути/байты и отсутствие sidecar; оба результата сравниваются с единственным исходным набором. Никаких migration/rebuild/relink/quarantine/prune/repair/recovery, новых FFI-ветвей или изменений формата.

**Менять исполнителю только:** `core/library/src/db/startup_probe.rs` в существующей проверке схемы и необходимые приватные helpers, подраздел «Отчёт исполнителя E44» ниже. **Не трогать:** все остальные файлы, миграции, зависимости, session/FFI, исторические назначения и отчёты. Любое расширение требует нового решения координатора.

**Защищённые новые тесты:** весь `core/library/src/db/startup_probe_version_tests.rs` и единственное `#[cfg(test)] mod startup_probe_version_tests;` в `core/library/src/db/mod.rs`, от нового защитного коммита. Планировщику разрешены только эти два файла и этот новый верхний раздел. Все прежние protected-файлы/подключения и полные опоры ниже остаются неизменными; особо E44/r1_5 — `a9d09e08184bda13bef04e4adcd647166460fee8`, прежние lower-файлы/подключения — `9971b103b6d0e15be826ec1bb10e4ed36ccc9487`. Новый SHA добавляется, старые не заменяются.

### Тесты и baseline E44

Независимый pre-edit корпус координатора: `/tmp/plinth-sql-dec30-TI5rd52H/matrix-before.log` — true 1–4 дают Ok; все шесть ложных понижений дают Ok; >4 даёт Unsupported. Это причина RED новых тестов, не регрессия SQL-этапа.

Десять новых отдельных тестов используют только подлинные завершённые checked-in `core/ffi/tests/fixtures/startup_schema_pairs/v1-healthy/library.db` … `v4-healthy/library.db` через `include_bytes!`, без синтетической реконструкции схемы. Четыре контроля требуют Ok с точным номером. Шесть отрицательных 2→1, 3→1/2, 4→1/2/3 меняют только `[60,64)` и требуют ровно Malformed. Для каждого входа выполняются оба вызова с теми же захваченными байтами; после каждого проверяются полный исходный inventory, DB/WAL/SHM и удаление scratch, затем проверяются оба исхода. WAL/SHM здесь отсутствуют и обязаны остаться отсутствующими; действующие отдельные WAL-тесты сохраняются.

**Фактический первый baseline:** 0 GREEN/10 runtime RED, exit 101; все десять возвращают Incomplete оба раза. Исходные `core/library/tests/fixtures/db/v1.db` … `v4.db` имеют пользовательские строки, но только meta launches=1, без journal_id/journal_seq. Координатор назначил единственную коррекцию: использовать готовые healthy schema-pairs DB напрямую, без подготовки marks или изменения fixture-файлов; после коррекции выполнен точный baseline из `core`: **4 GREEN/6 runtime RED/0 ignored**, exit 101, `/tmp/plinth-e44-version-corrected.log`. Старый лог `/tmp/plinth-e44-version-baseline.log` сохранён как диагностика единственной коррекции; production не менялся, реализация запрещена до Astra max.

### Проверки и приёмка E44

Из `core`: `CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 cargo +1.98.1 test --locked --offline -p plinth-library --lib startup_probe_version_tests -- --test-threads=1`; после реализации все десять GREEN. Scoped fmt нового файла: `rustfmt +1.98.1 --edition 2024 --check library/src/db/startup_probe_version_tests.rs`; `git diff --check`.

После Astra max и реализации нужны прежние lower/WAL/Unsupported/malformed/incomplete проверки, неизменный FFI E44 и поимённая сверка всех 254 исходов с SQL-этапом: ожидается 247 PASS/7 FAIL → 248 PASS/6 FAIL, ровно E44 FAILED → ok; это прогноз, не выполненная проверка. Нужны Android runtime, поимённый CI и независимое Astra max после кода; пять snapshot RED и M110 остаются, слияние запрещено.

**Готово, когда:** новый lower-набор 10/0; настоящие схемы, WAL и прежние исходы сохранены; E44 сменился единственным ожидаемым образом; protected diff пуст; Astra max/CI/runtime подтверждены. **Остановиться и написать:** нужен файл вне allowlist, сомнение в oracle/решении, нарушение инвариантов либо вторая неожиданно упавшая проверка после одной попытки исправления.

### Отчёт планировщика E44

Фактически `gpt-6.1-sol`, `xhigh`; разрешённые тесты и план записаны перед запуском. Исходная ветка чистая на `320a40f28901c17339331166094204ad29ba0d5c`; независимая матрица координатора прочитана, все шесть ложных успехов подтверждены. Production и старые тесты не изменены; первый baseline неожиданно дал 0/10, все исходы Incomplete; scoped rustfmt и diff --check прошли. Причина подтверждена read-only: исходные migration fixtures не имеют journal marks при пользовательских строках; координатор явно переназначил готовые полные schema-pairs DB, без подготовки marks. Единственная коррекция дала требуемые **4 GREEN/6 runtime RED/0 ignored**, exit 101; каждый RED имеет оба ложных Ok с пониженным номером после всех bytes/inventory/cleanup проверок. Точная команда выполнена из `core` с заданными offline/locked/toolchain/profile flags; лог `/tmp/plinth-e44-version-corrected.log`. Scoped rustfmt нового файла и `git diff --check` прошли. После сохранённой остановки по лимиту подтверждены неизменность старых E44/lower-опор, только три назначенных файла, ровно одно test-only подключение и сохранность исторического текста; scoped fmt/diff повторно зелёные. Защитный коммит `86123cc1b6c5e3795c86c6dc76895d07808163f1` содержит ровно план, новый test-файл и единственное подключение; полный SHA добавлен отдельным документальным коммитом. Прежние WAL/FFI/Android/CI сейчас не запускались: подготовка ограничена новым набором, production не менялся. Граф запрошен координатором и отстаёт; обновление здесь не выполнялось.

```text
db::startup_probe_version_tests::genuine_schema_1_is_accepted_twice ok
db::startup_probe_version_tests::genuine_schema_2_is_accepted_twice ok
db::startup_probe_version_tests::genuine_schema_3_is_accepted_twice ok
db::startup_probe_version_tests::genuine_schema_4_is_accepted_twice ok
db::startup_probe_version_tests::schema_2_declared_1_is_malformed_twice FAILED
db::startup_probe_version_tests::schema_3_declared_1_is_malformed_twice FAILED
db::startup_probe_version_tests::schema_3_declared_2_is_malformed_twice FAILED
db::startup_probe_version_tests::schema_4_declared_1_is_malformed_twice FAILED
db::startup_probe_version_tests::schema_4_declared_2_is_malformed_twice FAILED
db::startup_probe_version_tests::schema_4_declared_3_is_malformed_twice FAILED
```

### Отчёт исполнителя E44

Фактически `gpt-6.1-sol`, `high`; без подагентов. Прочитаны задание, правила, m0002/m0003/m0004, защищённый lower-набор и допуск Astra max `docs/work/journal-e44-lower-pre-20261230.md` основного клона. Ветка была чистая на `bd6a6cead2ddcc359043b78c4495b7b517757fff`; baseline координатора принят: library 300/6, FFI 247/7. Применены rust-patterns/rust-testing. Граф запрошен координатором и отстаёт.

Изменены только `validate_schema` и приватный helper в `startup_probe.rs`: таблица будущей m0002 проверяется через `sqlite_schema` с `COLLATE NOCASE`; все перечисленные будущие m0003/m0004 колонки — через `pragma_table_xinfo` и `eq_ignore_ascii_case`, включая generated. Проверка выполняется по той же SQLite-транзакции DB/WAL, что `user_version`, до обязательных объектов; посторонние таблицы/колонки/индексы не запрещаются. Захват, бюджеты, typed errors, WAL/SHM, чтение версии, проекция, cleanup и session не менялись.

Свежий полный `CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 cargo +1.98.1 test --locked --offline -p plinth-library --lib -- --test-threads=2` из `core`: **306 PASS/0 FAIL/0 ignored**, exit 0, `library.log`; включает все 10 новых lower и прежние WAL/Unsupported/malformed/incomplete. Полный FFI с теми же flags и `-p plinth-ffi --lib -- --test-threads=1`: **248 PASS/6 прежних FAIL/0 ignored**, ожидаемый exit 101, `ffi.log`. Поимённая `compare.py` PASS: library совпадает по всем 306 именам с baseline координатора, ровно шесть новых lower FAILED → ok; FFI совпадает по всем 254 именам с SQL-этапом, ровно E44 FAILED → ok, прочие 253 исхода неизменны, независимый `sql-expected.txt` совпал. Пять прежних snapshot RED и M110 сохраняются; merge/release запрещены.

Все логи и скрипты — `/tmp/plinth-e44-code-sol/`. Workspace `cargo +1.98.1 fmt --all -- --check` PASS. `protection.py` PASS: все прежние полные protected-опоры, test-модули и подключения неизменны, новые version-tests и весь db/mod.rs точны на `86123cc1b6c5e3795c86c6dc76895d07808163f1`, исторический документ и текст до/после этого отчёта сохранены; diff содержит только два назначенных файла. Production не корректировался после проверок; неожиданных падений и repair attempts нет. Workspace `CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 cargo +1.98.1 clippy --workspace --all-targets --locked --offline -- -D warnings` PASS, exit 0, `clippy.log`; `git diff --check` PASS. Локальный коммит этой реализации содержит ровно два назначенных файла; итоговый SHA передан координатору отдельно. Push не выполнялся. Android runtime, независимые WAL-first/отдельные признаки, CI, Astra max после кода и публикация — координатору; здесь не заявлены.

### Ревью E44

_Отдельные Astra max до реализации и после неё ещё не выполнены._


## Следующее назначение: три SQL-отказа E41/E42/E48, 2026-12-30

- **Ветка/worktree:** `work/journal-ffi-expectations`, `/home/puflik/src/Plinth-journal-ffi-expectations`; **основа:** `a5d7a5469b6e41f5cb58f424c26ef1e071154d0b`.
- **Данные:** журнал/SQLite/CRDT; **исследование/ревью:** `gpt-6-astra`, `max`; **планировщик, назначенный и фактический:** `gpt-6.1-sol`, `xhigh`; **исполнитель затем:** `gpt-6.1-sol`, `high`, узкая правка guard, без подагентов.
- **Решение:** [Astra max, три SQL-отказа](/home/puflik/src/Plinth/docs/work/journal-loss-post-20261230.md:29), строки 29–55; этот конкретный план требует отдельного Astra max до кода и независимого Astra max после. Прежние назначения ниже остаются историей; новые разрешения ограничены этим разделом.

### Цель и решение SQL-этапа

1. Под прежним root-lock, после M102, до `device()` и обычного Database/Journal open использовать существующий безопасный захват; обычный захваченный `device` уже успешно разобран существующей проверкой в DeviceId.
2. Полная существующая `inspect_journal` захваченных snapshot/имеющегося tail успешна, `mark.seq > 0`; знак id и пустая проекция значения не имеют. Принятый полным инспектором SnapshotOnly достаточен только для отказа; запасная инспекция одного snapshot после ошибки полной пары эту предпосылку не заменяет.
3. При одновременных 1–2 основной `library.db` физически отсутствует по захвату либо исходная SQL-проба дала ровно Malformed/Incomplete: сохранить классификацию до сведения к общему None; Ok, включая None(mark)/seq=0/ложную старую версию, не подходит. WAL/SHM сохранить полностью.
4. Access/Unsupported/ResourceLimit, ошибки путей/metadata/read/cleanup и Unsupported/ResourceLimit любой выполненной journal-инспекции сохраняют типизированный Storage раньше AMBIGUOUS. Общая завершающая проверка источников идёт после всех фактически выполненных инспекций, до решения. При успешных проверках вернуть точный `CoreError::Unavailable`: `Невозможно определить актуальные данные библиотеки. Доступные исходные файлы сохранены.`

### Файлы, инварианты и защита SQL-этапа

**Менять исполнителю только:** production-префикс `core/ffi/src/session.rs` до test-модуля и новый «Отчёт исполнителя SQL-этапа» здесь. Сохранить все принятые отказы, lock/M102, бюджеты, безопасные типы/пути, scratch/cleanup, Android alias/filesDir. Не открывать оригинальные SQLite/Journal, не создавать device/SQL/snapshot/tail/pending/backup; без rebuild/relink/quarantine/prune/выбора источника. Без device, повреждённого snapshot/обеих сторон и нулевой истории новая ветвь не применяется; свежая установка прежняя.
**Защищённые тесты и полные опоры:** [весь действующий перечень](#инварианты-и-файлы-следующего-этапа), включая session test-модуль `16bde1f4c8a0520c0104b786b6aab47cd089cfb1` и online_api test-модуль `51232b2aba623c8764317d7ffc46aacfb4c11e38`. Не менять lower probe/inspect, helpers/подключения, corpus, API/зависимости, остальные файлы и исторический остаток/65 E. Новые тесты/опоры не нужны: существующие отдельные A/H защищены, реальные runtime RED уже подтверждены; E44 в этап не входит.

### Тесты и приёмка SQL-этапа

Повторно прочитанный baseline `/tmp/plinth-loss-code-sol/after.log`; CI `52611231795` подтверждён координатором: **254 имени, 244 PASS/10 FAIL/0 ignored**, три цели ниже FAILED; это не свежий runtime планировщика. Только их переходы дают прогноз **247/7**, остальные **251** исход неизменен:
```text
api::online_api::tests::damaged_sql_with_a_liked_online_track_refuses_twice
session::tests::corrupted_sql_header_refuses_without_quarantine_or_rebuild_twice
session::tests::deleted_sql_with_remaining_device_and_journal_refuses_twice
```
До/после из `core/` с `CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0`: `cargo +1.98.1 test --offline --locked -p plinth-ffi --lib -- --test-threads=1`; сохранить полные before/after, реальные exit 101 и сверить все 254 имени, ровно три FAILED → ok. Адресно A/H: две точные ошибки и две полные описи относительно единственного исходного post-fault набора; H с явным rebuild/relink на независимых копиях сохраняет GREEN.
Обязательны все прежние loss/equal-mark/schema/WAL, healthy/reopen, M101/E45/M102/M103, lock/E49/новые установки; `cargo +1.98.1 fmt -p plinth-ffi -- --check`, `cargo +1.98.1 clippy --offline --locked -p plinth-ffi --all-targets -- -D warnings`, все [действующие защиты](#инварианты-и-файлы-следующего-этапа) и `git diff --check`; готовность — точные 247/7 без других переходов, все A/H и описи проходят.
Координатор независимо проверяет Linux (отсутствие/DE-первую страницу/56-byte SQL, обе попытки/описи, version 17 → Storage) и Android runtime нового production на обычном filesDir-пути. Исполнитель не выдаёт эти проверки за свои; семь RED запрещают merge/release и общую гарантию безопасного recovery.
Новый RED/иной исход/необходимость иных файлов/сомнение в защите — стоп и отчёт; после неожиданного падения одна попытка исправления, при повторе стоп. Только локальный `git commit --only -F`; без push/main/merge/rebase/release.

### Отчёт планировщика SQL-этапа

Фактически `gpt-6.1-sol`, `xhigh`, без подагентов; окна координатора 48%/23%. Проверены все 254 уникальных имени baseline и три целевых FAILED; production/защита не менялись, новых сборок/runtime не запускалось. Граф запрошен координатором и отстаёт; Linux/Android, CI и итоговое Astra max остаются координатору.
Проверены точная основа/ветка, побайтовая неизменность всего прежнего документа и всех 65 строк E, единственный изменённый файл и `git diff --check`; новые разрешения не расширяют защиту нижних исторических заданий.

### Отчёт исполнителя SQL-этапа

Фактически `gpt-6.1-sol`, `high`, без подагентов; основа `7129547b9f8f0646d885fb0746f4b94dbe28564c`, ветка/worktree подтверждены чистыми. Допуск Astra max: `/home/puflik/src/Plinth/docs/work/journal-sql-precheck-20261230.md`; окна от координатора 62%/25%. Свежий before до production: `/tmp/plinth-sql-code-sol/before.log`, exit 101, 254 уникальных имени = 244 PASS/10 FAIL/0 ignored; все 254 исхода совпали с ранее сверенным CI baseline `/tmp/plinth-loss-code-sol/after.log`. Production сохраняет исходную SQL-классификацию до None; новый отказ требует захваченный валидный device и успешную полную инспекцию с seq > 0, после всех typed Storage и завершающей проверки. Production blob `828facc41206d757d8304f7073138fc6db65a666`. Адресный единый прогон трёх A и трёх независимых H (две session rebuild и online rebuild/relink), `--exact --nocapture`: 6/6 PASS, exit 0, `/tmp/plinth-sql-code-sol/ah.log` и `ah-names.txt`; A выполняют оба точных отказа и обе полные описи от исходного post-fault набора, H сохранили явное восстановление. Scoped fmt и строгий Clippy PASS, exit 0 (`fmt.log`, `clippy.log`); все полные защиты/подключения, test-модули и 65 E PASS (`protection.log`), скрипт один раз повторён после исправления рабочего каталога, production не дорабатывался. Полный after `/tmp/plinth-sql-code-sol/after.log`: exit 101, 254 уникальных имени = 247 PASS/7 FAIL/0 ignored. Поимённая сверка `/tmp/plinth-sql-code-sol/compare.log` PASS: ровно три перечисленных A перешли FAILED → ok, остальные 251 исход неизменны, весь итог совпал с независимым прогнозом `expected3.txt`. Все прежние loss/equal-mark/schema/WAL/healthy/reopen/M101/E45/M102/M103/lock/E49/новые установки сохранили исходы; E44/M110 и другие семь прежних RED остаются открытыми и запрещают merge/release. Изменены только production-префикс session.rs и этот отчёт; diff --check PASS, исторический документ и protected tests/helpers/опоры неизменны. Production не исправлялся после проверки; единственный повтор проверки был исправлением cwd скрипта защит. Выполняется только локальный коммит двух файлов; push/CI, независимые клиентские Linux/Android runtime и итоговое Astra max за координатором, эти результаты здесь не заявлены. Граф запрошен координатором и отстаёт; независимые Linux/Android и итоговое Astra max выполняет координатор.

## Следующее назначение: дополнительные отказы при потере журнала, 2026-12-30

Этот этап заменяет прежние разрешения ниже только в описанном объёме; production сейчас не реализован. Начать исполнение можно после независимого Astra max ревью именно этого плана.

- **Ветка/worktree:** `work/journal-ffi-expectations`, `/home/puflik/src/Plinth-journal-ffi-expectations`; **production-основа:** `09b3496a13e7412a65fb8ccfdf906643fb6b32a5`, **тестовая основа:** `99416be334b22d94ccbcc848e17393f000ec9d7e` (тот же production).
- **Данные:** да, журнал/SQLite/CRDT; **исследователь:** `gpt-6-astra`, `max`; **планировщик, назначенный и фактический:** `gpt-6.1-sol`, `xhigh`; **исполнитель затем:** `gpt-6.1-sol`, `high`, достаточный для ограниченной правки существующего guard, без подагентов.
- **Решение до кода:** `/home/puflik/src/Plinth/docs/work/journal-equal-review-20261230.md:47–86`, «Следующий ограниченный производственный этап — допуск до кода», Astra max; координатор отдельно фиксирует ревью этого назначения до старта Sol high. После реализации требуется независимое Astra max.

### Цель, контекст и решение следующего этапа

Добавить только ранние точные отказы при доказанной потере/расхождении журнала: 16 защищённых RED должны стать GREEN при неизменных остальных 238 исходах. Прочитать этот верхний план, решение Astra по указанному диапазону, `core/ffi/src/session.rs` (open/root-lock/M102 и `refuse_equal_mark_conflict`, сейчас строки 273–387), существующие `journal_input_{fixture,tests}.rs`, `journal_loss_{fixture,tests}.rs`, E08/healthy в `r9b_tests.rs`. Общий startup-guard, snapshot-corruption, M101/M110, recovery и UI требуют отдельных этапов.

В существующем guard под root-lock, после M102, до device/обычного Database/Journal open и любых записей в исходники, использовать прежний безопасный захват и SQL-пробу. **Общая предпосылка каждого нового AMBIGUOUS:** успешная завершённая SQL-проба схемы 1–4, `mark = Some(...)`, `seq > 0`; значение/знак journal id значения не имеет. Пустая пользовательская проекция после удалений всё равно удовлетворяет предпосылке. Новая/пустая SQL без такой метки, повреждённая SQL и returned-only journal этим этапом не классифицируются. Прежний equal-mark отказ всех восьми доменов сохраняется.

При этой предпосылке добавить ровно три основания для `CoreError::Unavailable` с единственным точным текстом **AMBIGUOUS:** `Невозможно определить актуальные данные библиотеки. Доступные исходные файлы сохранены.`

| Дополнительное основание до обычного open | Действие |
|---|---|
| Snapshot физически отсутствует по безопасному захвату, независимо от tail; включая отсутствующий/пустой journal | Точный AMBIGUOUS; ничего отсутствующего не создавать. Ошибка чтения/тип/ссылка не являются отсутствием и сохраняют Storage. |
| Полная инспекция имеющегося snapshot/tail успешна, но journal id либо seq отличается от SQL | Точный AMBIGUOUS при любом направлении отставания и любой видимой проекции, включая равную; утрата tail с валидным старым snapshot включена. |
| Snapshot присутствует; полная инспекция даёт Incomplete **либо Malformed**; независимая инспекция тех же захваченных snapshot-байтов без tail успешна | Точный AMBIGUOUS, включая оборванный последний байт и повреждённый третий tail-кадр E08/r9b. Полный ошибочный журнал не объявлять Healthy и не чинить для сравнения. |

Самостоятельный snapshot должен полностью проходить существующий `inspect_journal`, включая CRC/Yrs/зависимости/проекцию; заголовка или CRC недостаточно. Дополнительная инспекция использует только уже захваченные байты, без повторного чтения или изменения источников. Если snapshot сам Malformed/Incomplete, новая ветвь не применяется: прежние 16 snapshot-corruption конфликтов остаются отдельной подготовкой. Unsupported/ResourceLimit **в любой выполненной инспекции**, ошибки безопасного захвата/проверки/очистки сохраняют прежний типизированный Storage, приоритет этих ошибок не терять через AMBIGUOUS/legacy fallback. Не превращать ошибки в None/Healthy через `.ok()`/`unwrap_or_default`.

### Инварианты и файлы следующего этапа

Сохранить lock/busy и M102 до отказов, конечный бюджет и ограничение каждого захвата до чтения/выделения памяти, safe types/компоненты пути без следования ссылкам, WAL/SHM, проверку device, приватный scratch вне core и cleanup-контроль SQL-probe при любом его результате. Общую завершающую проверку источников выполнить после всех фактически выполненных инспекций и до решения. Access, Unsupported, ResourceLimit, metadata/read/copy/cleanup не превращать в отсутствие/legacy fallback. Не создавать snapshot/tail/device/SQL/mark/pending и не запускать обычный open для сравнения. Сохранить Android-only обработку точного системного alias и обычный filesDir-путь.

Каждый из 16 целевых тестов обязан выполнить **два точных AMBIGUOUS**, после каждого — полную опись имён/путей/байтов, равную единственному исходному post-fault набору; не подменять её данными после первого запуска. Сохранить 23 equal-mark отказа, пять здоровых schema/WAL, независимый journal-oracle, все прежние предметные healthy/reopen, M102, M101/E45/M103/E49 и их действующие исходы. Валидный snapshot-only с совпадающими метками/проекцией не становится новой положительной гарантией. Запрещены auto-repair, выбор/смешивание копий, recovery без Core и M110/UI выбора.

**Менять исполнителю только:** production-префикс `core/ffi/src/session.rs` до `#[cfg(test)] mod tests`, включая необходимые приватные helpers, и подраздел «Отчёт исполнителя следующего этапа» этого верхнего назначения. **Не трогать:** test-модуль session и все protected tests/helpers/подключения, нижние probe/inspect, API, зависимости, новые файлы, остальные документы и исторический остаток/65 E. Изготовитель corpus, сознательно открывающий отставшую SQL, не менять и не запускать на новом HEAD вместо закреплённой версии.

**Защита:** весь `startup_schema_pairs_fixture.rs` от полного `99416be334b22d94ccbcc848e17393f000ec9d7e`; остальные 53 файла schema-группы — от `ea7638f5498d93cf0e8aafa2a1809a0d59fc40ec`. Прежние полные опоры из таблицы «Неизменные опоры и новая линия защиты» ниже остаются действующими: b91a1a80d6fe37ff834dd1aec26318769dfd0c6c (input), c250c368e8e6be75544724b3e69e335b44756aa4 (preflight/M110), 9971b103b6d0e15be826ec1bb10e4ed36ccc9487 (четыре нижних test-файла и подключения), f24c6718b608d4cecf4620048c09bb21d44f463a (loss), 7437714138ed6e57c2e07865bc9e42975494060c (E08), a9d09e08184bda13bef04e4adcd647166460fee8 (E44), 1a17fe534adcab06e4b2c8bf996ba8fcbd2fb514 (E46), f4e66e2921fd8bfba4f0539037efc1ae2cc565ee (lib.rs), test-модули session от 16bde1f4c8a0520c0104b786b6aab47cd089cfb1 и api/online_api от 51232b2aba623c8764317d7ffc46aacfb4c11e38. Исторические ea7638f/63165e6 не переписаны. Никаких изменений/игнорирования/подавления/ослабления защищённых тестов.

### Тесты, baseline и проверки следующего этапа

Отдельные действующие regression tests уже написаны в защищённых source-файлах, перечисленных выше; новых искусственных тестов/опор не требуется по допуску Astra. Планировщик проверил свежий runtime на том же production после пяти текстов: **254 имени = 228 PASS/26 runtime FAIL/0 ignored**, exit 101, `/tmp/plinth-loss-plan-sol-B7Zmf42v/after.log`; сверка всех имён и всех 16 исходных RED — `compare.log`, `actual-ffi.txt`. Это выполненный baseline, не прогноз. Ожидается **244/10**, ровно следующие 16 FAILED → ok; это прогноз до реализации:

<!-- loss-target16-begin -->
```text
journal_input_tests::empty_projection_after_deletions_with_lost_tail_preserves_all_inputs_twice
journal_input_tests::empty_projection_after_deletions_with_missing_journal_preserves_all_inputs_twice
journal_input_tests::missing_last_tail_byte_preserves_latest_projection_and_all_inputs_twice
journal_input_tests::missing_whole_last_frame_preserves_latest_projection_and_all_inputs_twice
journal_loss_tests::empty_replacement_journal_refuses_and_stays_empty_twice
journal_loss_tests::lagging_sqlite_with_deletions_in_newer_snapshot_refuses_and_preserves_inputs_twice
journal_loss_tests::lagging_sqlite_with_deletions_in_newer_tail_refuses_and_preserves_inputs_twice
journal_loss_tests::lagging_sqlite_with_new_operations_refuses_and_preserves_both_versions_twice
journal_loss_tests::missing_compacted_snapshot_refuses_and_preserves_all_inputs_twice
journal_loss_tests::missing_journal_after_deletions_refuses_and_preserves_latest_sql_twice
journal_loss_tests::missing_journal_directory_refuses_and_preserves_latest_sql_inputs_twice
journal_loss_tests::missing_newer_tail_above_old_snapshot_refuses_and_preserves_latest_sql_twice
journal_loss_tests::missing_only_tail_refuses_without_creating_a_snapshot_or_tail_twice
journal_loss_tests::missing_snapshot_with_newer_tail_refuses_and_preserves_all_inputs_twice
journal_loss_tests::missing_tail_after_deletions_refuses_and_preserves_latest_sql_twice
r9b_tests::damaged_third_tail_frame_with_snapshot_blocker_preserves_all_four_likes_twice
```
<!-- loss-target16-end -->

Из `core/`, `CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0`: до кода выполнить новый `cargo +1.98.1 test --offline --locked -p plinth-ffi --lib -- --test-threads=1` в before.log; после — ту же команду в after.log. Оба полных прогона ожидаемо exit 101 из-за прежних RED; записать реальные exit. Адресно выполнить все 16 с `--exact --test-threads=1 --nocapture` (обе описи и AMBIGUOUS), `startup_schema_pairs_tests::`, прежние предметные healthy и equal-mark/M102/lock/опоры. Scoped `cargo +1.98.1 fmt -p plinth-ffi -- --check`, строгий `cargo +1.98.1 clippy --offline --locked -p plinth-ffi --all-targets -- -D warnings`, все полные защиты и `git diff --check` обязательны. Новые рабочие логи сохранить до ревью, текущие временные пути не требуются для воспроизведения: 16 имён и все критерии записаны здесь.

Поимённую сверку выполнить этим скриптом, передав before.log/after.log (из `core/`):

```python
import re, sys
from pathlib import Path
text = Path("../docs/work/journal-ffi-expectations.md").read_text()
block = text.split("<!-- loss-target16-begin -->", 1)[1].split("<!-- loss-target16-end -->", 1)[0]
targets = set(block.split("```text\n", 1)[1].split("```", 1)[0].splitlines())
assert len(targets) == 16

def outcomes(path):
    pairs = re.findall(r"^test (\S+) \.\.\. (ok|FAILED|ignored)$", Path(path).read_text(), re.M)
    assert len(pairs) == len(dict(pairs)) == 254
    return dict(pairs)

before, after = map(outcomes, sys.argv[1:3])
assert set(before) == set(after)
assert list(before.values()).count("ok") == 228
assert list(before.values()).count("FAILED") == 26
assert list(after.values()).count("ok") == 244
assert list(after.values()).count("FAILED") == 10
assert {name for name in before if before[name] != after[name]} == targets
assert all(before[name] == "FAILED" and after[name] == "ok" for name in targets)
print("254 names; exact 16 FAILED -> ok; other 238 outcomes unchanged")
```

Координатор отдельно запускает независимый Linux-клиент destructive-входов на отдельных копиях и Android runtime нового кода на обычном filesDir-пути. Сборка APK не заменяет runtime; исполнитель фиксирует, что именно проверил координатор, не выдаёт прогноз за проверку. Остаточные 10 RED запрещают merge/release, даже при точном ожидаемом переходе; полного исправления потери данных этот узкий отказ не заявляет.

### Готово и остановки следующего этапа

Готово: ровно 16 целевых переходов, остальные 238 неизменны, обе попытки и описи проходят, scoped fmt/Clippy и защиты зелёные; независимые клиенты и итоговое Astra max за координатором. При новом RED/ином переходе — стоп с разбором, не корректировать прежние ожидания. При сомнении/необходимости иных файлов — вопрос в отчёте; после неожиданного падения одна попытка исправления, при повторе стоп/отчёт/локальный коммит. Работать только в назначенных ветке/worktree, commit через `git commit --only -F`; без push/main/merge/rebase/release, публикацию выполняет координатор.

### Отчёт планировщика следующего этапа

Фактически `gpt-6.1-sol`, `xhigh`; production не менялся. Сверены точные 16 имён `/tmp/plinth-dec30-review-wFbLIm1c/target16.txt`; прогноз `/tmp/plinth-dec30-review-wFbLIm1c/loss-expected.txt` равен baseline с единственными 16 переходами к 244/10. Защита, исходный тестовый RED и подробные результаты коррекции ниже; все исторические назначения/65 E сохранены. До Sol high требуется Astra max этого плана; после кода — отдельное Astra max. Граф отстаёт; обновление, независимые клиенты, CI и push остаются координатору.

Второй коммит меняет только этот документ: новая защита fixture побайтово совпадает с `99416be334b22d94ccbcc848e17393f000ec9d7e`; остальные опоры и полный исторический остаток повторно проверены (`protection-final.log`). Встроенный скрипт сверки исполнился на текущем runtime и **прогнозном файле**, не на новом production (`next-plan-check.log`); имена в плане побайтово совпали с утверждёнными 16. Scope diff и `git diff --check` чисты; новых сборок/Clippy/workspace/клиентских runtime для этого docs-only этапа не запускалось. Независимые Linux/Android выполняет координатор; 26 фактических RED остаются, merge/release запрещены.

### Отчёт исполнителя следующего этапа

Фактические модель/effort: `gpt-6.1-sol`, `high`; назначение и допуск Astra max прочитаны. Начальный HEAD `98a6b705d4db9b43f3ca8a8509d19734421b4b26`, ветка/worktree сверены, исходный статус чистый. Применены rust-patterns/rust-testing/git-workflow; граф отстаёт по сообщению координатора. Новый before выполняется в `/tmp/plinth-loss-code-sol/before.log`; production ещё не менялся. Независимые Linux/Android до и после кода выполняет координатор.

Свежий before: exit 101, 228 PASS/26 runtime FAIL/0 ignored, 254 имени, `/tmp/plinth-loss-code-sol/before.log`. Добавлены только три предусмотренных основания отказа; независимая snapshot-инспекция условна, использует захваченные байты, финальная проверка идёт после неё, типизированные Storage сохранены. Прежняя equal-mark ветвь не ограничена `seq > 0`. Production написан без последующих коррекций. After: exit 101, 244 PASS/10 прежних runtime FAIL/0 ignored, `/tmp/plinth-loss-code-sol/after.log`; сверка всех 254 имён и прогнозного файла подтвердила ровно 16 FAILED → ok, остальные 238 неизменны. Scoped fmt и строгий Clippy прошли (exit 0; `fmt.log`, `clippy.log`), полная защита также exit 0 (`protection.log`), включая 994 fixture, schema corpus, прежние тесты/подключения, test_api/online/session, исторический остаток и 65 E. Все 16 адресных `--exact --test-threads=1 --nocapture` прошли, каждая защищённая проверка выполнила обе попытки и исходные описи; schema-группа 11/11 и 34 прежних healthy/equal-mark/M102/lock контроля прошли (`verify.log`, exit 0; `target-01..16.log`, `schema.log`, `control-01..34.log`, точные имена в `controls.txt`). Защиты/Android-путь не менялись. Первая команда fmt ошибочно выполнена из корня без Cargo.toml, после исправления каталога на core прошла; дополнительная проверка API сначала искала отсутствующий test-модуль в api/mod.rs, заменена точной полной сверкой mod.rs/test_api.rs с прежней опорой и прошла; production/test исходники для этого не менялись.

Итог: изменены только production-префикс session.rs и этот отчёт; `git diff --check` чист. Все проверки используют Rust 1.98.1/offline/locked и `CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0`. Непредусмотренных изменений исходов нет, production-коррекций не потребовалось. Координатор сообщил, что независимые Linux/Android до кода воспроизвели потерю данных; итоговые проверки клиентов после кода и независимое Astra max выполняет координатор, их завершение этим отчётом не утверждается. Оставшиеся 10 RED запрещают merge/release; полнота startup/recovery не заявляется. Локальный коммит включает только два назначенных файла; SHA передаётся координатору с результатом, push/main/merge/rebase/release не выполняются.

## Отдельное назначение: пять точных AMBIGUOUS, 2026-12-30

- **Ветка/worktree:** `work/journal-ffi-expectations`, `/home/puflik/src/Plinth-journal-ffi-expectations`; **основа:** `09b3496a13e7412a65fb8ccfdf906643fb6b32a5`.
- **Данные:** да, журнал/SQLite/CRDT; **планировщик, назначенный и фактический:** `gpt-6.1-sol`, `xhigh`, без подагентов; проверенные координатором окна 57%/25%, постоянное разрешение действует.
- **Решение до правки:** Astra `gpt-6-astra`, `max`, `/home/puflik/src/Plinth/docs/work/journal-equal-review-20261230.md:37–45`, раздел «Решение коллизии пяти ожиданий»; независимое итоговое ревью остаётся координатору.

### Цель и решение

Исправить ошибочное назначение Astra от 28 декабря: только локальный строковый литерал `core/ffi/src/startup_schema_pairs_fixture.rs:20` становится точным AMBIGUOUS `Невозможно определить актуальные данные библиотеки. Доступные исходные файлы сохранены.` Имя константы и все строгие проверки сохраняются. CHOICE для M110/returned-only в `startup_preflight_fixture.rs` не менять; альтернативы текста и произвольный Err запрещены. Это отдельное исключение к исторической защите ea7638f только для указанного литерала, не разрешение исполнителю менять тесты.

### Файлы и инварианты

**Менять сейчас:** только этот верхний отдельный раздел задания и единственный указанный литерал; если scoped rustfmt требует переноса определения, допустим лишь этот перенос с объяснением. **Не трогать:** production, остальные тесты/подключения, corpus/изготовитель, API/зависимости и все прочие файлы. Исторический остаток ниже, включая 65 строк E, сохраняется побайтово; обе попытки, две полные post-fault описи, независимые предпосылки, пять здоровых schema/WAL и 18 прежних AMBIGUOUS защищены.

### Тесты, проверки и готовность

Новых искусственных тестов для коррекции текста не требуется по явному допуску Astra: имеющиеся пять `tampered_refuses_twice`, пять healthy и 18 независимых AMBIGUOUS достаточны. Полный runtime до правки на этой основе уже выполнен координатором: `/tmp/plinth-equal-mark-eXZ6yJ4c/dec30.log`, SHA из `dec30-sha`, **254 имени = 223 PASS/31 FAIL/0 ignored**, exit 101. Планировщик перепроверил полный набор исходов и оба сообщения каждой из пяти text-only ошибок; исходные описи не различаются. Это прочитанное свидетельство, не новый before-прогон планировщика.

После правки из `core/`: `CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 cargo +1.98.1 test --offline --locked -p plinth-ffi --lib -- --test-threads=1`; ожидается **228/26**, ровно пять поимённых FAILED → ok, остальные 249 исходов без изменений, весь набор совпадает с `/tmp/plinth-equal-mark-eXZ6yJ4c/expected-ffi.txt`. Отдельно выполнить `startup_schema_pairs_tests::` с `--test-threads=1 --nocapture` (все 11 тестов, обе попытки и описи, пять healthy). Затем `cargo +1.98.1 fmt -p plinth-ffi -- --check`, все действующие опоры и `git diff --check`; полный прогон ожидаемо exit 101 из-за 26 прежних RED. Новый исход/имя, отличие описи или необходимости иных правок — стоп и отчёт; после неожиданного падения одна попытка исправления, при повторе стоп. Merge/release запрещены остаточными RED.

### Отчёт планировщика

Фактически `gpt-6.1-sol`, `xhigh`. Исходный HEAD и `dec30-sha` равны полному SHA основы; в свежем before у каждой из пяти ошибок обе попытки дали именно AMBIGUOUS вместо ошибочного CHOICE, других ошибок этих пяти нет. Свежий полный after: **228 PASS/26 FAIL/0 ignored**, exit 101, 72.71s; `/tmp/plinth-loss-plan-sol-B7Zmf42v/compare.log` подтвердил ровно пять разрешённых переходов и неизменность остальных 249 исходов, все 254 имени совпали с `expected-ffi.txt`. Адресный schema-прогон — **11/0**, exit 0: обе попытки пяти строгих отказов и обе полные описи проходят, пять здоровых пар и независимый journal-oracle проходят. Scoped fmt exit 0; строка после замены имеет 111 символов, переноса rustfmt не понадобилось. `protection.log` подтверждает все прежние опоры, test-модули session/online_api, нижние подключения, исторический суффикс и 65 E; единственное отличие fixture от ea7638f — разрешённый литерал. Первый скрипт опор ошибся расположением нижних подключений; одна корректировка только проверочного скрипта дала exit 0, исходники при этом не менялись. Проверка 16 будущих целей подтвердила все текущие RED и прогноз только их переходов к **244/10**, без исполнения production. Логи и проверочные скрипты — `/tmp/plinth-loss-plan-sol-B7Zmf42v/`. Граф запрошен координатором в основном клоне и отстаёт; обновление здесь не выполняется. Два локальных коммита: первый — это назначение и литерал; второй закрепит фактический полный SHA только fixture и самодостаточный следующий production-план, без production сейчас; push/merge/release выполняет только координатор.

**Новая полная опора только fixture:** `99416be334b22d94ccbcc848e17393f000ec9d7e` — весь `core/ffi/src/startup_schema_pairs_fixture.rs` после единственной замены литерала. Первый коммит содержит ровно назначение и этот fixture; diff fixture от этой опоры пуст. Исторический `ea7638f5498d93cf0e8aafa2a1809a0d59fc40ec` сохраняется: только fixture теперь защищён новым SHA, остальные 53 файла прежней schema/corpus/изготовитель-группы и все другие опоры остаются на прежних полных SHA. Этот docs-only коммит фиксирует фактический SHA без самоссылки и не даёт следующему исполнителю права менять тесты.

## Узкое назначение: системный Android-префикс, 2026-12-29

- Координатор назначил отдельную Android-регрессию после `0074cf57992c122a34c5724301b08bc9b61d7486`; назначенная и фактическая модель исполнителя — `gpt-6.1-sol`, `high`, без подагентов; окна координатора 91%/14%, постоянное разрешение действует.
- API 35, uid приложения: исходный `getFilesDir()/core` даёт 0/22 Storage; `Os.readlink(/data/user/0)` равен точному `/data/data`; контрольный системный путь даёт 22/22. Свидетельства координатора: `/tmp/plinth-equal-mark-eXZ6yJ4c/android-result.log`, `android-path.log`.
- Разрешены только production `core/ffi/src/session.rs` и этот отдельный верхний отчёт. До любых записей заменить исключительно абсолютный `/data/user/0/<обычный пакет>/files/core` на литерал `/data/data` с тем же суффиксом, только при системном symlink `/data/user/0` и точном read_link `/data/data`; остальные пути, Linux и все прежние проверки сохраняются. Никаких canonicalize, `..`, иных доверенных ссылок, изменений тестов/API/платформенных флагов.
- Проверки исполнителя: scoped fmt, строгий Clippy, все опоры и diff; Android-кросс-сборку и исполнение выполняет координатор сразу после сигнала готовности. Отдельный `git commit --only -F`, без push/слияния; история и 65 строк E сохраняются побайтово.

### Отчёт Android-исполнителя

- Реализован приватный Android-only helper перед `create_dir_all`: точная строковая форма с одним обычным package-компонентом, `symlink_metadata` только системного alias, побайтовое равенство результата `read_link` литералу `/data/data`; результирующий путь применяется ко всему открытию, включая сохранённый `Core.dir`. Прочие пути заимствуются без изменений; прежние проверки компонентов/файлов сохранены.
- `cargo +1.98.1 fmt -p plinth-ffi -- --check` и `git diff --check` — exit 0. Все действующие полные опоры b91a1a80/c250c368/9971b103/ea7638f5/f24c6718/74377141/a9d09e08/1a17fe53, весь schema corpus, lib.rs от f4e66e29, test-модули session от 16bde1f4 и api/online_api от 51232b2 — побайтово совпали. История задания от прежнего действующего назначения, включая 65 строк E, побайтово совпала с 0074cf57; изменены только два разрешённых файла.
- Первый скрипт опор завершился после успешных сравнений ошибкой пути `online_api.rs` (файл расположен в `api/`); единственная корректировка проверочного пути дала exit 0, production при этом не менялся. `cargo +1.98.1 clippy --locked --offline -p plinth-ffi --all-targets -- -D warnings` — exit 0, 2m15s; Android-кросс-сборка и runtime остаются у координатора, уведомлённого сразу после готовности исходника. Нового Linux-runtime не запускал: весь добавленный путь исключён cfg Android, прежний production побайтово сохранён. Локальный коммит включает только session.rs и этот отчёт; push/слияния не выполняются.

## Действующее назначение: дополнительный отказ при равных метках, 2026-12-29

Исторические назначения ниже сохранены; их старые разрешения этот этап не расширяют.

- **Ветка/worktree:** `work/journal-ffi-expectations`, `/home/puflik/src/Plinth-journal-ffi-expectations`; **основа:** `f3fcd73189852fed553918f14e95bb8acacfdf55` (принятая E46/M102).
- **Данные:** да, журнал/SQLite/CRDT; **планировщик, назначенный и фактический:** `gpt-6.1-sol`, `xhigh`; лимиты проверены координатором, без подагентов; **исполнитель:** `gpt-6.1-sol`, `high`.
- **План до кода:** положительное Astra `gpt-6-astra`, `max`, [journal-m102-review-20261229.md](https://github.com/Puflik/Plinth/blob/main/docs/work/journal-m102-review-20261229.md), раздел «Следующий рабочий шаг»; локальный источник — `/home/puflik/src/Plinth/docs/work/journal-m102-review-20261229.md:15–25`; после кода требуется независимое Astra max.

### Цель, контекст и решение

Добавить отказ для доказанного расхождения канонических пользовательских проекций при одинаковых `journal id/seq`; все 23 случая должны дать AMBIGUOUS с сохранением исходников; 18 тестов станут GREEN, пять сохранят только известный текстовый RED. Это дополнительный запрет, не положительный допуск полного startup-guard: M101 и M110, guarded-open без quarantine/prune и отдельный recovery без Core остаются открытыми.

После успешного root-lock и прежнего M102, до `device()`, обычного Database/Journal open и любых записей в исходники: удерживая lock, полностью и ограниченно захватить существующие обычные SQL+WAL/SHM и snapshot/tail, проверить типы без разыменования ссылок и валидность существующего device; независимо получить проекции существующими `probe_sqlite`/`inspect_journal`.

Только если обе инспекции успешны, схема поддерживаемая и завершённая 1–4, метки id/seq равны, а канонические проекции хотя бы одного из **всех восьми доменов** различаются, вернуть **AMBIGUOUS:** `CoreError::Unavailable` с точным текстом `Невозможно определить актуальные данные библиотеки. Доступные исходные файлы сохранены.` Не сравнивать лишь метки или один домен; не выбирать «свежую» сторону, не смешивать копии, не вызывать start_over/rebuild/repair для сравнения. SQL-проба не является integrity_check/quick_check и не доказывает здоровье остальных страниц каталога.

### Инварианты и границы

- До чтения/выделения памяти проверить размеры и конечный общий бюджет захвата: число файлов, каждый размер и суммарные байты, включая WAL/SHM и весь snapshot/tail; ограничить также перечисление и потоковое копирование, учитывать рост между stat/read. Существующие лимиты probe/inspect не увеличивать; проверка после неограниченного `fs::read` недопустима. `Access`/`ResourceLimit`, ошибки metadata/read/copy/cleanup → существующий `Storage`/`io_error` до записи в исходники; ошибка чтения не означает отсутствие.
- Проверять `symlink_metadata` для исходных файлов и компонентов пути; не следовать symlink, включая dangling, не захватывать каталоги/спецфайлы вместо обычных источников. WAL/SHM нельзя потерять, ограничившись main db; отсутствующие файлы до решения не создавать. Непригодный тип/невозможность безопасного захвата → Storage с сохранением исходников.
- Отсутствие/неполнота/ошибка формата, неравные метки и returned-only journal явно вне гарантии этого этапа: сохранить прежнюю ветвь через явный разбор классификаций. `Malformed`/`Incomplete` не называть Healthy и не прятать через `.ok()`/`unwrap_or_default`; `Unsupported` сохранить существующей типизированной ошибкой. Дальнейший прежний авторемонт вне области остаётся незакрытым риском, а не свидетельством безопасности.
- Scratch: уникальный атомарно созданный закрытый каталог **вне core/** под приватным родителем; на Android допустим сосед `filesDir/core`, наличие `/tmp` не предполагать. Писать/чистить только своё, созданное текущей попыткой; при обрыве остаток не источник и не основание ремонта, следующая попытка берёт новое имя. Root-lock удерживать до решения; исходники, device, mark/pending и счётчик запусков не менять, кроме разрешённого lock.
- Особый cleanup-контроль нижнего SQL-probe (`startup_probe.rs:114–123` сейчас теряет cleanup-error на Err): после **любого** возврата, включая `Malformed`/`Incomplete`/прочий Err, проверить отсутствие ожидаемого уникального scratch-пути через `symlink_metadata`. Только `NotFound` подтверждает очистку; существование любого типа либо другая I/O-ошибка → Storage **без удаления остатка**, до решения о прежней ветви. Нижний алгоритм не менять, ошибку очистки исходной классификацией не заслонять.
- В целевом случае оба открытия дают точный AMBIGUOUS, после каждого полная исходная опись имён/путей/байтов равна единственной post-fault описи; crash/retry сохраняет источники. Сохранить приоритет busy-lock и M102, detector/E45/M101/E47/M103, пять здоровых schema/WAL, обычные healthy/reopen, все предметные результаты и **E49 неизменным GREEN**; E49/M110 этим отказом не закрываются.

### Коллизия пяти защищённых ожиданий — отдельный блокер

`journal_input_fixture.rs:16–17` (два equal_marks) и `startup_preflight_fixture.rs:24–25` (16 доменных случаев) требуют **AMBIGUOUS**, как правило двух расходящихся копий в `docs/work/journal-startup-guard.md:561` и `docs/work/journal-loss.md:170`: `Невозможно определить актуальные данные библиотеки. Доступные исходные файлы сохранены.`

Пять `startup_schema_pairs_tests::{v1,v2,v3,v4,committed_wal}_tampered_refuses_twice` защищённой опоры ea7638f требуют **CHOICE** (`startup_schema_pairs_fixture.rs:20,247`): `Требуется выбрать копию для восстановления библиотеки.` Источник коллизии — Astra `journal-ffi-schema-decision-20261228.md:69–70` в основном клоне, требующий CHOICE этим пяти вопреки общему соглашению; CHOICE относится только к M110/одной возвращённой копии. По уточнению координатора приоритет **AMBIGUOUS всем 23**: никаких schema-зависимых сообщений/хаков для зелёных тестов и никаких изменений пяти защищённых опор. Корректировка опоры и согласование отклонения от прогноза Astra — отдельный этап координатора; до него ожидается **223/31**, а не 228/26.

### Файлы и защищённые тесты

**Планировщику сейчас:** только этот документ, без кода/новых тестов/диагностики. **Исполнителю затем:** только production-часть `core/ffi/src/session.rs` (включая приватные helpers) и подраздел «Дополнительный отказ равных меток» в «Отчёте исполнителя» этого документа. Прочие файлы, API, нижние алгоритмы, зависимости, Android, логи/rustdoc/KDoc вне требуемого сравнения, подключения и все protected tests не менять/не удалять/не глушить/не ослаблять; 65 строк E (49+16) и исторический остаток сохранить побайтово.

Все полные опоры из исторического раздела «Неизменные опоры и новая линия защиты» действуют. Дополнительно явно: session test-модуль целиком от `16bde1f4c8a0520c0104b786b6aab47cd089cfb1`, `r1_12_tests.rs` от `1a17fe534adcab06e4b2c8bf996ba8fcbd2fb514`, test-модуль online_api.rs от `51232b2aba623c8764317d7ffc46aacfb4c11e38`. Неизменные исходники 23 A уже защищены; новые тесты/тестовый SHA не требуются. Полные опоры/подключения проверить по прежнему перечню; для двух test-модулей сравнивать bytes от `#[cfg(test)]\nmod tests {`, не production-префикс.

### Тесты, baseline и воспроизводимые проверки

Существующий свежий полный baseline на `f3fcd73189852fed553918f14e95bb8acacfdf55`: **254 имени = 205 PASS/49 runtime FAIL/0 ignored**, exit 101; все 23 целевых A runtime RED. Планировщик проверил сохранённые результаты, нового runtime не запускал. Свидетельства: `/tmp/plinth-m102-sol-nbqcgt_y/ffi.log`, `/tmp/plinth-m102-baseline/expected-ffi.txt`; текущий прогноз `/tmp/plinth-equal-mark-eXZ6yJ4c/ambiguous-ffi.txt` — 223/31, только ожидаемый исход. Старый прогноз `{expected-changes.txt,expected-ffi.txt}` на 228/26 больше не действует до отдельной корректировки пяти опор. Ниже воспроизведение не зависит от сохранности этих временных файлов.

Из `core/` назначенного worktree **до кода** выполнить первый полный прогон; после кода — второй, отдельные адресные прогоны всех 23 случаев с `--exact --test-threads=1 --nocapture` (обе описи и точный AMBIGUOUS; пять известных текстовых RED), scoped fmt/Clippy и сравнение всех имён. Логи хранить до ревью, фиксировать реальные exit; полный before/after ожидаемо exit 101 из-за оставшихся RED. Скрипт проверяет ровно 18 переходов и неизменность остальных 236 исходов, затем печатает все полные имена и исходы:

```bash
plinth_check_dir="$(mktemp -d)"
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
cargo +1.98.1 test --locked --offline -p plinth-ffi --lib -- --test-threads=1 > "$plinth_check_dir/before.log" 2>&1
# Здесь выполняется разрешённая реализация; затем:
cargo +1.98.1 test --locked --offline -p plinth-ffi --lib -- --test-threads=1 > "$plinth_check_dir/after.log" 2>&1
python3 - "$plinth_check_dir/before.log" "$plinth_check_dir/after.log" <<'PYCOMPARE'
from collections import Counter
from pathlib import Path
import re, sys

def read(path):
    pairs = re.findall(r'^test (\S+) \.\.\. (ok|FAILED)$', Path(path).read_text(), re.M)
    assert len(pairs) == len(dict(pairs)) == 254, path
    return dict(pairs)

before, after = map(read, sys.argv[1:])
domains = 'block_entry merge_decision play_event playlist_entry playlist setting subscription track_user'.split()
orientations = ('left_sql_right_tail', 'right_sql_left_tail')
changed = {f'startup_preflight_tests::{d}_{o}_twice' for d in domains for o in orientations}
changed |= {f'journal_input_tests::equal_marks_{d}_sql_with_other_tail_preserves_all_inputs_twice' for d in ('deleted', 'liked')}
choice_tests = {f'startup_schema_pairs_tests::{v}_tampered_refuses_twice' for v in ('v1', 'v2', 'v3', 'v4', 'committed_wal')}
assert len(changed) == 18 and len(choice_tests) == 5
assert all(before[n] == 'FAILED' for n in changed | choice_tests)
assert Counter(before.values()) == {'ok': 205, 'FAILED': 49}
expected = {n: ('ok' if n in changed else status) for n, status in before.items()}
assert after == expected, sorted(n for n in set(after) | set(expected) if after.get(n) != expected.get(n))
assert Counter(after.values()) == {'ok': 223, 'FAILED': 31}
for name, status in sorted(after.items()):
    print(f'test {name} ... {status}')
print('254 совпавших имени; ровно 18 FAILED -> ok; пять известных CHOICE RED; остальные исходы неизменны')
PYCOMPARE
cargo +1.98.1 fmt -p plinth-ffi -- --check
cargo +1.98.1 clippy --locked --offline -p plinth-ffi --all-targets -- -D warnings
```

Сохранить список 23 полных имён, все 254 before/after исхода и адресные логи. Для каждого из пяти CHOICE RED вывод обязан доказать оба AMBIGUOUS (#1/#2) и отсутствие любых inventory differences: в `tampered_twice` ошибки описи накапливаются в том же финальном assert после каждой попытки, поэтому допустимы только две строки несовпадения текста CHOICE/AMBIGUOUS; Ok, Storage, иная ошибка или изменение файлов недопустимы. Не выдавать пять RED за GREEN; компиляция/окружение не заменяют runtime RED. В корне выполнить `git diff --check`, сверить scope (только два назначенных файла), 65 E-строк, все исторические опоры/подключения и оба test-модуля с полными SHA; пустой diff protected tests обязателен. Для нынешней документальной правки достаточно scope/согласованности/побайтового сохранения и diff --check: новых тестов или сборок не нужно.

### Готово, когда; остановка и ревью

Все 23 случая дают два AMBIGUOUS с неизменными описями; 18 тестов GREEN и пять остаются RED строго из-за известной коллизии текста, полный FFI ровно **223 PASS/31 FAIL** до отдельной корректировки опоры, те же 254 имени, обязательные контроли/опоры неизменны, scoped fmt/Clippy и diff чистые, отчёт с фактическими моделью/effort/коммитом/командами/ограничениями заполнен. Новый RED — стоп; дополнительные переходы требуют отдельного объяснения. Недостаточная граница, изменение protected tests или нужда в общем отказе `Malformed`/`Incomplete` — стоп и вопрос в отчёте; сначала отдельная подготовка оставшихся 16 A, а не расширение текущего допуска. Одна коррекция неожиданного сбоя, второе падение — стоп. После кода независимое Astra max; **с остаточными RED merge/release запрещены**. Работать только в своей work-ветке; сейчас коммит только документа, без push, публикация у координатора.

### Отчёт планировщика дополнительного отказа, 2026-12-29

Фактически `gpt-6.1-sol`, `xhigh`; назначенная модель/effort совпадают, подагентов нет. Прочитаны обязательные малые документы/диапазоны и принятое Astra max ревью; граф запрошен в основном клоне и отстаёт. Сохранённый baseline машинно сверён: 205/49, все 23 целевых RED. После уточнения координатора прогноз пересмотрен: только 18 переходов дают 223/31; пять неизменных CHOICE RED требуют описанного доказательства AMBIGUOUS/обеих описей. Прогноз 228/26 недействителен до отдельной корректировки опоры. Реализация/тесты/диагностика/сборки не запускались. Добавлено только это самодостаточное назначение; исходный документ сохранён историческим хвостом. Первая вспомогательная проверка остановилась на SyntaxError не-ASCII bytes-литерала до исполнения; исправлен только проверочный скрипт, повторная полная сверка PASS. Подтверждены побайтовый исторический хвост, ровно 65 неизменных E-строк, девять прежних групп/подключение lib.rs, оба защищённых test-модуля, единственный изменённый документ, исполняемость приведённого поимённого сравнения и чистый git diff --check. Все 254 прогнозных имени/исхода совпали с ambiguous-ffi.txt (223/31); это сверка прогноза, не выполненная реализация. Локальный коммит содержит только документ через git commit --only -F; push/main/merge/rebase/release не выполняются, публикация у координатора. Результат с SHA передаётся координатору отдельно; остаются коллизия пяти опор, независимое Astra max после кода и M110/E49.

### Отчёт исполнителя — дополнительный отказ равных меток

Фактически `gpt-6.1-sol`, `high`, без подагентов; назначение совпадает. Ветка и HEAD проверены: `work/journal-ffi-expectations`, `88affa956b1d0d6264ee3af3bc48dd3fa155d4c5`. Граф ранее запрошен координатором и отстаёт. Прочитаны обязательные документы и Astra max допуск. Свежий before: `/tmp/plinth-equal-code-sLy1FLp4/before.log`, runtime **205 PASS/49 FAIL/0 ignored**, 254 имени, exit 101; ожидаемый исход подтверждён до кода. Добавлен вызов после lock/M102 до device/обычного open. Захват использует шесть фиксированных имён без перечисления, проверяет суммарный бюджет 256 MiB и device 4 KiB до чтения/выделения, try_reserve_exact и потоковый read с одним байтом проверки роста; symlink_metadata/тип и identity/size/mtime/ctime сверяются до и после. Существующий device проверяется без записи. SQL+WAL/SHM пробуются лишь в собственном атомарно созданном 0700 sibling scratch; нижний путь проверяется через symlink_metadata после любого результата, остаток не удаляется. После чистого probe удаляется только пустой собственный wrapper. Оба независимых успешных результата сравнивают канонические восемь доменов при равных id/seq; Malformed/Incomplete явно оставляют историческую ветвь, Unsupported/Access/ResourceLimit остаются Storage.

Первый after: **223 PASS/31 FAIL**, exit 101 (`after-before-arm-correction.log`). По замечанию координатора исправлены архитектурные O_NOFOLLOW: ARM/aarch64 0x8000, x86/x86_64 0x20000, NONBLOCK 2048; сверены libc 0.2.189 и Android NDK 28.2.13676358 fcntl.h. Остальные targets отказывают Storage при захвате существующего источника; их поддержка не доказана. Строгая проверка компонентов также отвергает системный Android symlink, например возможный /data/user/0; исключение доверенного системного префикса не назначено, это остаётся ограничением и требует решения/проверки на устройстве. Изначальный scoped fmt выявил только четыре форматных блока, применена коррекция только назначенного файла, повтор PASS; финальный runtime и адресные прогоны завершены. Финальный after (`after.log`): **223 PASS/31 FAIL/0 ignored**, exit 101; before/after имеют ровно те же 254 имени. `compare.py` PASS (`compared-ffi.txt`): ровно 18 требуемых FAILED → ok, остальные 236 исходов неизменны, в том числе E49/M110 и все предметные контроли. Полные списки: `before-ffi.txt`, `after-ffi.txt`. Все 23 имени: `target-names.txt`; фактические exit: `targeted-results.txt`; отдельные `exact-01.log`–`exact-23.log` получены с `--exact --test-threads=1 --nocapture`. 18 exact GREEN; пять exact RED имеют только две строки CHOICE/AMBIGUOUS (#1/#2), строго `Unavailable` с заданным AMBIGUOUS, ни одного отличия описи; машинное доказательство `exact-proof.txt`. После всех прогонов `/tmp/.plinth-startup-*` отсутствуют. Все адреса относительны `/tmp/plinth-equal-code-sLy1FLp4/`.

Выполнены из `core/` с `CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0`: `cargo +1.98.1 test --locked --offline -p plinth-ffi --lib -- --test-threads=1` до/после; для каждого целевого имени аналогичная команда с фильтром и `--exact --test-threads=1 --nocapture`; `cargo +1.98.1 fmt -p plinth-ffi -- --check` PASS (`fmt.log`); `cargo +1.98.1 clippy --locked --offline -p plinth-ffi --all-targets -- -D warnings` PASS, exit 0 (`clippy.log`). Проверены кодовые архитектурные константы, но Android runtime/кросс-сборка этим исполнителем не выполнены. Fault injection для cleanup/Access/ResourceLimit, подмена компонентов во время capture и crash процесса не исполнялись; существующие protected runtime доказывают два обычных повторных отказа с описями. До/после metadata обнаруживают изменения, но не заявляется защита от злонамеренной одновременной подмены промежуточного каталога. Пять коллизий CHOICE, общий startup-guard (M101/M110, guarded-open/recovery без Core), системные Android aliases и независимое Astra max остаются открытыми; merge/release запрещены. Локальный коммит только этих двух файлов, SHA передаётся координатору отдельно; push/main/merge/rebase/release не выполняются. Protection PASS: все полные опоры, два test-модуля, 65 E-строк, исторический документ и scope. Остаточные пять CHOICE RED остаются отдельным блокером.

## История до назначения сравнения равных меток

Ниже полностью сохранён прежний документ на f3fcd73; слова «текущий»/«следующий» и старые допуски описывают соответствующий исторический этап.


> Актуальное назначение E46/M102 заменяет границы прежних этапов ниже.

## Текущая точка на 2026-12-29

- **Ветка/worktree:** `work/journal-ffi-expectations`, `/home/puflik/src/Plinth-journal-ffi-expectations`; **основа:** `4b79f7f0ad299bdc49f75924a920d7f55126e818`.
- **План до реализации:** Astra `gpt-6-astra`, `max`, положительно оценила этот узкий план: `/home/puflik/src/Plinth/docs/work/journal-e48-review-20261229.md:21–28`; E48 принята, его защита сохраняется.
- **Планировщик, назначенный и фактический:** `gpt-6.1-sol`, `xhigh`; окна координатора 64%/10%, разрешение Sol действует; **исполнитель:** `gpt-6.1-sol`, `high`.
- **Цель и данные:** ранее принятая ветвь E46/M102 — отказ при существующей `library.db.damaged`, сохраняющий исходники; это не завершённый startup-барьер или доступное восстановление, M110 остаётся открытым.
- **Порядок:** проверить метку после успешного root-lock, перед `device()`, SQLite/Journal open и любыми repair; lock сохраняет приоритет.
- **Точный отказ A:** `CoreError::Unavailable` с текстом `Невозможно определить актуальные данные библиотеки. Доступные исходные файлы сохранены.`
- **Проверка метки:** без следования ссылкам; любой существующий тип — свидетельство, только `NotFound` означает отсутствие; прочие ошибки чтения вернуть существующим Storage/io_error.
- **Инварианты:** не читать/снимать метку через `take_mark`, не ремонтировать и не создавать device/pending; при отсутствии метки прежняя ветвь открытия неизменна.
- **Менять исполнителю:** только production-префикс `core/ffi/src/session.rs` между успешным root-lock и `device()`/Database::open; в этом документе — только «Отчёт исполнителя».
- **Защищено целиком:** существующий `#[cfg(test)] mod tests` в `session.rs` от `16bde1f4c8a0520c0104b786b6aab47cd089cfb1`; `r1_12_tests.rs` от `1a17fe534adcab06e4b2c8bf996ba8fcbd2fb514`; test-модуль online_api.rs от `51232b2aba623c8764317d7ffc46aacfb4c11e38`; все прежние опоры сохраняются.
- **Не трогать:** protected tests, исходные 49+16 строк, остальные файлы, зависимости, публичный API, Database/Journal lower semantics, Android и E49/M110; новых тестовых опор для этой реализации не нужно.
- **До кода:** подтвердить адресный E46 A runtime RED; полный baseline всех 254 сейчас выполняет координатор, лог `/tmp/plinth-m102-baseline/ffi.log`; результат не подменять ожиданием.
- **После кода:** E46 A GREEN — два отказа и неизменная опись; detector, E45/M101, E47/M103, lock, здоровые reopen и E49 GREEN.
- **Полный FFI:** ровно одна смена исхода, 205 PASS/49 прежних FAIL из 254; сверять имена, не только число.
- **Проверки:** scoped fmt, строгий Clippy, diff/все опоры обязательны; неожиданный сбой — одна коррекция, затем стоп.
- **Приёмка:** новое независимое Astra max после кода; только work-ветка, никакого main/merge/release с 49 RED; E49 GREEN и неизменен, M110 не снимается.
- **Отчёт планировщика:** восстановлено только назначение; исторический остаток побайтово сохранён; cargo и новые тесты не запускались: существующая защита уже принята, эта правка документальная; push и подагентов нет.

## Историческая шапка этапов 2026-12-28–29

Следующие сведения сохраняют контекст конкретных прежних назначений. Их формулировки «текущий», «следующий» и «требуется ревью» относятся к моменту соответствующего этапа; актуальный статус указан выше и в итоговом разделе «Ревью».

- **Ветка:** `work/journal-ffi-expectations` · **Ворктри:** `/home/puflik/src/Plinth-journal-ffi-expectations`.
- **Основа:** `f4e66e2921fd8bfba4f0539037efc1ae2cc565ee`, ответвление корпуса FFI от `work/journal-ffi-schema-tests`, не текущий main.
- **Коммит новой защиты E21–E36:** `f24c6718b608d4cecf4620048c09bb21d44f463a` — задача и оба отдельных test-only файла; полный SHA закреплён последующим отдельным docs-коммитом. Историческая опора `63165e63ad96949960f25f372ec85eae3f76423f` сохраняет своё значение.
- **Основа E08:** `15f02cbdacca3f3ec2abaddcd3b1127e993fd522`; **новый коммит защиты E08:** `7437714138ed6e57c2e07865bc9e42975494060c`; полный SHA закреплён этим последующим отдельным docs-коммитом; защищает только `core/ffi/src/r9b_tests.rs`.
- **Откуда:** `journal-ffi-schema-review-20261228.md:33–53` в основном клоне; `journal-input-review-20261227.md:20–49`; матрица `journal-startup-guard.md:734–841`.
- **Данные пользователя:** да, журнал/восстановление; этот план сам поведения приложения не меняет.
- **Исследование и ревью:** `gpt-6-astra`, `max`; принятый отчёт разрешает план, не реализацию барьера.
- **Планировщик предыдущего docs-only этапа, фактический:** `gpt-6.1-sol`, `xhigh`; лимиты переданы координатором 62%/10%, действует разрешение Sol; подагенты не запускались.
- **Планировщик защиты E21–E36, назначенный и фактический:** `gpt-6.1-sol`, `xhigh`, 2026-12-28; окна переданы координатором 41%/22%, действует разрешение Sol; подагентов нет.
- **Планировщик E08, назначенный и фактический:** `gpt-6.1-sol`, `xhigh`, 2026-12-28; окна координатора 10%/17%, разрешение Sol действует; подагентов нет.
- **Исследователь временного E46, назначенный и фактический:** `gpt-6.1-sol`, `xhigh`, 2026-12-28; окна координатора 75%/27%, разрешение Sol действует; подагентов нет.
- **Основа постоянной пары E46:** `da0dc81f48b1815e917e03b54db74283a53c2700`; **текущий коммит защиты E46:** `1a17fe534adcab06e4b2c8bf996ba8fcbd2fb514` — итоговый отформатированный тест и задание; cmp, проектный fmt, E45/E47, detector дважды и scoped Clippy GREEN, A ожидаемо runtime RED после обеих попыток; независимое Astra max до production обязательно. `d507849963d8ff89ee5a9e0243ea699dee6cf69d` сохраняется как историческая опора до форматирования.
- **Планировщик E46, назначенный и фактический:** `gpt-6.1-sol`, `xhigh`, 2026-12-28; окна координатора 13%/33%, разрешение Sol действует; подагентов нет.
- **Основа E44:** `5092f5359732221bf03bc599cbfc171d05d61fd3`; **коммит защиты E44:** `a9d09e08184bda13bef04e4adcd647166460fee8` — самостоятельная A/O-пара и задание; защищает весь `core/ffi/src/r1_5_tests.rs`. Старый baseline/O GREEN, A ожидаемо runtime RED после обеих ошибочных Ok, проектный fmt/строгий scoped Clippy GREEN; независимое Astra max до production обязательно.
- **Основа E41/E42:** `b3f3b403b6172bb91fac0973b107fd318f8e9d0c`; **коммит защиты E41/E42:** `16bde1f4c8a0520c0104b786b6aab47cd089cfb1` — четыре самостоятельных A/H и задание; защищает только существующий `#[cfg(test)] mod tests` в `core/ffi/src/session.rs`, не production-префикс.
- **Планировщик E41/E42, назначенный и фактический:** `gpt-6.1-sol`, `xhigh`, 2026-12-29; окна координатора 86%/45%, действует постоянное разрешение Sol; подагентов нет.
- **Исполнитель production:** этим документом не назначается и не допускается.
- **План до реализации:** принятое Astra `gpt-6-astra`, `max`, ревью 16 тестов и допуск E08 — `journal-loss-16-review-20261228.md:56–71` основного клона; координатор назначил ровно этот этап. После новой E08-опоры требуется независимое Astra max до любого production.

## Цель

Сохранить проверяемое состояние плана после подготовки тестов E48: отдельная защита зафиксирована, независимое Astra max ещё не выполнено. Эта docs-only правка уточняет навигацию и временные границы прежних назначений; поведение приложения и объём разрешённых работ не меняются.

### Историческая цель E41/E42 — этап завершён 2026-12-29

Назначение этапа E41/E42 от 2026-12-29: заменить только старые E41/E42 четырьмя самостоятельными A/H по назначению Astra max от 29 декабря. Оба старых baseline и два явных нижних rebuild на независимых копиях GREEN подтверждены до замены; две A дают содержательный runtime RED после двух попыток на неизменном production. Закрепляется отдельный полный SHA только test-модуля session.rs; E44/E46/E08/loss, прежние группы и 49+16 исходных строк неизменны.

### Общая цель матрицы

Закрепить поимённое соответствие всех 49 старых сценариев: действительный вход и утверждения → точные будущие имена/oracle → сохранённые предметные проверки. Смена доступности при повреждении записана прямо: отказ сохраняет источники, но не доказывает доступное восстановление.

## Контекст

Прочитаны корневые `AGENTS.md`, `docs/work/README.md`, `AGENT_ROLES.md`, `TEMPLATE.md`, `CODEX.md:35–57`, назначенные диапазоны двух ревью и старой матрицы. Исходники проверены адресно на основе выше. `graphify query "FFI journal_loss 49 startup guard M101 M103 R9" --budget 700` выполнен; граф со старыми ID не дал достаточной актуальной детализации. Поэтому основания сверены с Git; граф не обновлялся и отстаёт. Токен-расход CLI не сообщил, бюджет вывода 700, не измерение оплаты. Чужие изменения основного клона не принадлежат этой задаче.

Актуальная старая матрица содержит ровно 49 уникальных имён: r1_4 — 6, r9b — 2, r9e — 5, r9f — 7, journal_loss — 16 (первые пять файлов = 36); session — 7, r1_5 — 1, r1_12 — 3, online — 2 (соседи = 13). Все 49 существуют на Git-основе; новых/пропавших старых имён нет. Полные старые имена в E01–E49 приведены ровно по одному разу. Session/online содержат и другие тесты; это не разрешение менять соседей вне этих строк.

## Решение

Текущий статус — [завершённая подготовка E48](#текущая-точка-на-2026-12-29) с ожиданием Astra max. Исторический допуск одного этапа не распространяется на следующий; действующего назначения менять код здесь нет.

**История решения E08 от 2026-12-28:** Защита E21–E36 опубликована и принята независимым Astra max; отдельным следующим назначением допущен только E08 по `journal-loss-16-review-20261228.md:56–71`. Остальная матрица остаётся планом будущих отдельных этапов; production требует нового Astra max. Из 49 строк: **35** назначают startup-A, **13** сохраняют прежнюю защиту (включая Storage нового формата), **1** остаётся M110-блокером. 49 не означает разрешение заменить все тесты. По сверке координатора старое распределение **37 startup-замен / 12 сохраняемых** меняется ровно в двух строках: **E45/M101** возвращён в сохраняемые с прежней порчей до open; **E49/M110** исключён из разрешённых замен и остаётся блокером полного recovery-oracle. Поэтому теперь 35 A / 13 сохраняемых / 1 блокер; состав 49 имён тот же. Старое имя используется ровно один раз в колонке «Прежнее имя»; количество будущих самостоятельных сценариев больше 49.

### Точные oracle и общая проверка данных

**A:** тот же повреждённый/неполный/расходящийся вход; `CoreError::Unavailable` с текстом `Невозможно определить актуальные данные библиотеки. Доступные исходные файлы сохранены.` Две последовательные попытки, после КАЖДОЙ сравнить с исходной описью все относительные пути, типы, существование пустых каталогов и bytes. Включить db/WAL/SHM, device, snapshot/tail, saved-by-test, aside/quarantine, .damaged, pending/tmp и blockers. Единственное исключение — корневой обычный файл lock; каталог/ссылка с таким именем не исключаются. Не следовать неожиданным symlink. Ошибка чтения inventory — ошибка теста. Нельзя разрешать любой Err/Storage или только is_err.

Снять опись ПОСЛЕ внесения fault и закрытия всех writer, но ДО первого Core::open; при ошибочном Ok закрыть Core и собрать расхождения, затем выполнить вторую попытку независимо от первой. Никаких новых `Database::open`, `Journal::open`, catch_up/rebuild/repair на A после fault, включая «проверку» SQL: это меняет источники. Данные подтверждены заранее через API и точную независимую проекцию; после отказа их сохранность доказывают bytes, а не несуществующий рабочий Core. Никаких migration/count_launch, compaction/truncation, aside/prune, renew_device/pending.

**O:** исправный поддерживаемый вход → успешное открытие/reopen, точные прежние данные и обычный `StartupReport { database_recovered: false, restored_from_journal: false, journal_started_over: false }`. Новая установка действительно без истории; историческая пустота после удалений остаётся отдельной неизменной защитой, а не заменяется пустым Scratch. У уже открытого Core чтения после panic/ошибки записи защищаются прежними API-тестами.

**H:** отдельная самостоятельная исправно открываемая установка после явно завершённой нижней legacy-операции. Не копировать в A исправленные артефакты и не требовать Ok после её порчи. **P:** отдельный исправный Core с явно заданной `restore-pending`, без выдуманного автоматического start_over. H/P не доказывают доступ к восстановлению, когда Core не открылся.

Во всех H/P оставить точные прежние like/rating/mirror/playlist/passport/relink/report assertions, кроме явно заменённых автоматических startup-флагов. Добавить проверку точной проекции до/после и нетронутых соседей: users со всеми полями, playlists/entries с ID/дублями/позициями, plays и производными counters, decisions, subscriptions, blocklist, settings. Все эти домены должны быть нетривиальными; рецепт/ручные ожидаемые значения уже есть в `startup_schema_pairs_fixture.rs` и `startup_preflight_fixture.rs`, их самих не менять. Новая helper-подготовка пишет через существующие типы/`record_and_project`, не вводит production API. Не строить ожидаемое через production comparer/rebuild. Повтор API и последующий O/reopen сохраняют ожидаемую проекцию; mirror source.name/content неизменны. Если прежнее глобальное равенство (`playlists=[]`, `liked=[Кукушка]` и подобные) несовместимо с ненулевыми соседями, выполнить два независимых здоровых подслучая: без соседей все прежние буквальные assertions; с соседями — те же целевые эффекты плюс точная полная ожидаемая проекция со всеми заранее заданными соседями. Не заменять точное равенство contains/subset и не удалять исходный подслучай.

### Допустимая test-only подготовка H/P

1. H начинается в самостоятельном Scratch с прежними осмысленными операциями и исправной SQL; сохранить before-проекцию и old device/mirror. После закрытия Core только в этой H-подготовке compact и повредить snapshot. Открыть именно исправную SQL существующим `Database::open(..., IntegrityCheck::Skip)`; никакого Core::open повреждённого набора.
2. Подготовить новый валидный UUID test-only записью `device`; отдельно сам private writer проверяется только внутри `session::tests`. Вызвать существующий `plinth_sync::journal::start_over(journal_dir, new_device, &db, old_device) -> Result<usize, CoreError>`. Проверить carried и damaged aside, затем существующие `Journal::open` и `rebuild(&journal, &db) -> Result<(), CoreError>` для согласования SQL mark с новым журналом. Для online H существующий `relink(&mut journal,&db)` завершает catalog/passports, затем обеспечить согласованную проекцию/mark. Закрыть lower handles, лишь затем Core::open должен быть O дважды.
3. Если исходный сюжет потерял SQL, для H создать отдельную валидную пустую SQL; исходный A-набор не чинить. При явном rebuild использовать отдельную копию целого журнала с подтверждённым device, новую SQL и существующие rebuild/relink; это не recovery user-flow. Для двух смен создать два завершённых H-поколения; A каждого поколения проверяется отдельно.
4. P создаётся на здоровой пустой/ненулевой установке, закрытой при offline-подготовке; файл `restore-pending` с b"1" задаётся явно. Положительные/ошибочные вызовы настоящего `mark_restore_pending` только из `session::tests`; `renew_device` также только там. При ошибке writer сначала открыть Core, затем установить каталог blocker и вызвать private функцию; чтения остаются доступны. Нельзя расширять видимость private production функций ради других тестов.
5. До нового допуска Astra проверяет, что H сохранил superseded и потерю отсутствующего passport именно как у старого start_over, SQL/journal/device уже согласованы и report O честный. Если H не открывается согласованно, остановиться, а не ослаблять барьер или сам oracle. Точность H/P ещё предстоит доказать новым тестовым этапом; это план, не выполненная приёмка.

### Историческое назначение E08 от 2026-12-28: два самостоятельных преемника

A сохраняет все четыре предварительно прочитанных like, прежнюю порчу третьего tail-кадра (22, два перехода 8+length, XOR FF at+8) и `snapshot.tmp`-каталог. После закрытия writer/fault единственная исходная опись покрывает все пути/типы/bytes/sidecar/пустые каталоги, кроме обычного корневого lock, без обхода symlink. Ровно две попытки требуют буквального A, каждая сравнивается с этой описью; ошибочный Ok закрывается, первое нарушение/ошибка описи не пропускает вторую. Никаких post-fault Database/Journal open, SQL-запросов, repair или catch_up. Прежний `!liked(tracks[3])` явно отменён как потеря подтверждённой записи; точные SQL bytes доказывают сохранение четырёх like, а не пригодность восстановленного Core.

Здоровый контроль имеет отдельный Scratch: открыть Core и подтвердить четыре like до blocker; вызвать `panic_inside_the_lock`, проверить Internal и прочитать четыре like через настоящий poison-repair/compact. Следующая запись обязана дать `CoreError::Storage` с префиксом `journal: write snapshot: `, а не любой Storage/is_err. Четыре like читаются после ошибки и снятия blocker; успешная новая правка и все четыре сохраняются после reopen. OS-хвост не фиксируется. При невоспроизводимости этого пути/контекста — стоп, отчёт, без production или ослабления проверки.

## Инварианты

- Две попытки A выполняются даже при первом неверном Ok, все источники и sidecar сохраняются целиком.
- R9б не теряет четвёртый подтверждённый like; старое `!liked(tracks[3])` заменено сознательно выбранным отказом и сохранностью SQL.
- M101 использует прежние 2000 файлов и порчу трёх дальних страниц ДО open; M103 сохраняет расписание Healthy/NotDue/launch21 и отсутствие damaged-mark.
- Не подделывать автоматические started_over/recovered/restored отчёты в H/P; эти старые startup-обещания заменены A или отложены до recovery-решения.
- M110/C4 не закрывается ни A, ни H/P, ни старым успешным автоматическим импортом; выбор обоих источников без открытого Core остаётся обязательным.
- Никаких ignore/should_panic/allow/Suppress, снятия модулей, произвольных Err или «ожидаемых» противоречивых RED как допуска слияния production.

## Файлы

**Менять в текущем docs-only задании:** только `docs/work/journal-ffi-expectations.md`. Защита E48 — весь существующий test-модуль online_api.rs от `51232b2aba623c8764317d7ffc46aacfb4c11e38`; его не редактировать. Прежние защитные опоры сохраняются; E49 не трогать. Перечни ниже описывают прежние или будущие назначения, не расширяют текущую границу.

**Историческое docs-only назначение проверки d507849 от 2026-12-28:** отдельная проверка d507849 и отчёт, без правок исходников. Предыдущее назначение постоянной пары разрешало ровно два файла: этот документ и `core/ffi/src/r1_12_tests.rs`, только E46, соответствующие комментарии и локальные test-only помощники. `scanned`, `before_the_twentieth_launch`, E45/M101 и E47/M103 побайтово прежние. Временный probe ниже остаётся историческим экспериментом.

**Защищённые тесты E46 — статус на момент назначения 2026-12-28:** весь `core/ffi/src/r1_12_tests.rs` от `1a17fe534adcab06e4b2c8bf996ba8fcbd2fb514`; итоговые cmp/fmt/runtime/Clippy подтверждены отдельным этапом ниже, независимая приёмка Astra max ещё не завершена; исполнитель не меняет, не удаляет и не глушит эту защиту. E08 `7437714138ed6e57c2e07865bc9e42975494060c`, loss `f24c6718b608d4cecf4620048c09bb21d44f463a`, четыре прежние группы и все 49 исходных строк матрицы сохраняются. Production/API, прочие тесты, подключения, зависимости, E49/M110, main, merge/release и push вне назначения.

**Историческое назначение E08 — ровно два файла:** `docs/work/journal-ffi-expectations.md` и `core/ffi/src/r9b_tests.rs`. Основа E08 — `15f02cbdacca3f3ec2abaddcd3b1127e993fd522`; в r9b заменить только прежний E08 двумя указанными преемниками, добавить необходимые локальные test-only inventory/refusal helpers. E07 и `block_snapshots` побайтово прежние. Защищённые `journal_loss_fixture.rs`/`journal_loss_tests.rs` от f24c6718, все остальные тесты/матрица/production/подключения/dependencies не меняются. Запрещены H/P других групп, E46, session/online, lower tests, recovery API, merges/releases; E49 не менять и не объявлять закрытым. Широкий список ниже этим назначением не активирован.

**Защищённые тесты E08:** `core/ffi/src/r9b_tests.rs` целиком от нового отдельного опорного SHA в шапке после его фиксации; исполнитель не меняет, не удаляет и не глушит эту защиту. Новая опора не заменяет loss f24c6718 и четыре прежние группы.

**Историческое предложение allowlist от 2026-12-28; отдельный будущий этап требует нового допуска:**

| Путь | Разрешённая будущая область |
|---|---|
| `docs/work/journal-ffi-expectations.md` | Итог новой защиты, полный SHA/исходы/отчёт. |
| `core/ffi/src/journal_loss_fixture.rs` | Только cfg(test)-модуль: отдельные inventory/A/H helpers; прежний successful oracle сохраняется. |
| `core/ffi/src/journal_loss_tests.rs` | E21–E36, 13 поимённых A и три строгих O. |
| `core/ffi/src/r1_4_tests.rs` | E01–E06; Storage-страж не ослаблять. |
| `core/ffi/src/r9b_tests.rs` | E08 A/здоровый write-failure; E07 сохранить. |
| `core/ffi/src/api/r9e_tests.rs` | E09–E13 startup; H mirrors/passports/superseded; private renewal-тест уходит в session::tests. |
| `core/ffi/src/api/r9f_tests.rs` | E15–E20 A/P; E14 сохранить; private writer-тесты у session::tests. |
| `core/ffi/src/session.rs` | ТОЛЬКО существующий `#[cfg(test)] mod tests`: E41–E42 и новые private writer/renewal-тесты; E37–E40/E43 сохраняются. |
| `core/ffi/src/r1_5_tests.rs` | E44 ложный schema header A и здоровый предметный контроль. |
| `core/ffi/src/r1_12_tests.rs` | ТОЛЬКО E46 и test-only помощник внесения прежней порчи; E45/E47 не ослаблять. |
| `core/ffi/src/api/online_api.rs` | ТОЛЬКО существующий cfg(test)-модуль: E48 A/H; E49 не менять до отдельного recovery-решения. |

Новых helper-файлов/подключений не требуется: `journal_loss_fixture` уже root cfg(test), его test-only helpers доступны братским/дочерним тестовым модулям при нужной test-only видимости. Предлагаемые имена: `InputInventory::capture/compare`, `Fixture::verify_refusal_twice`, `prepare_completed_start_over`, `prepare_explicit_rebuild`, `seed_nontrivial_neighbors`; существующие `Snapshot::capture/validate/compare` и `Fixture::verify_twice` сохраняют строгую семантику успешного oracle. Не добавлять fail/success-переключатель, допускающий любой Err.

**Не трогать:** любые production строки, lib.rs и все подключения, Cargo.toml/lock, изготовитель/driver/corpus, нижние sync/library тесты, `AGENTS.md`, `CHANGELOG.md`, `tasks*.md`, `docs/decisions.md`, план и посторонние файлы. Исторический allowlist этапа E08 ограничен указанными двумя файлами; остальной будущий список вступает в силу лишь после отдельного решения координатора/Astra.

### Неизменные опоры и новая линия защиты

| Полный SHA | Что остаётся побайтово |
|---|---|
| `b91a1a80d6fe37ff834dd1aec26318769dfd0c6c` | `core/ffi/src/journal_input_fixture.rs`, `core/ffi/src/journal_input_tests.rs`; соответствующие cfg(test) подключения lib.rs. Три положительных контроля и девять отказов сохраняются. |
| `c250c368e8e6be75544724b3e69e335b44756aa4` | `core/ffi/src/startup_preflight_fixture.rs`, `core/ffi/src/startup_preflight_tests.rs`, их подключения. M110 точный CHOICE и обе ориентации всех восьми доменов не меняются. |
| `9971b103b6d0e15be826ec1bb10e4ed36ccc9487` | `core/library/src/db/startup_probe_tests.rs`, `core/library/src/db/startup_probe_wal_tests.rs`, `core/sync/src/journal/inspect_tests.rs`, `core/sync/src/journal/inspect_history_tests.rs` и их существующие подключения; пропуск inspect_history в исходном перечне исправлен по замечанию Astra max. |
| `ea7638f5498d93cf0e8aafa2a1809a0d59fc40ec` | `core/ffi/src/startup_schema_pairs_fixture.rs`, `core/ffi/src/startup_schema_pairs_tests.rs`, `core/ffi/tests/fixtures/startup_schema_pairs/` целиком, `core/library/tests/startup_schema_pair_corpus.rs`, `core/library/examples/make_startup_schema_pairs.rs`, `tools/journal_ffi_fixture_seed.rs`, `tools/make_startup_schema_pairs.sh`, все подключения. |
| `63165e63ad96949960f25f372ec85eae3f76423f` | Исторические `core/ffi/src/journal_loss_fixture.rs` и `core/ffi/src/journal_loss_tests.rs`: прежние 13 исходов явно заменяются только по E23–E29/E31–E36 с новой отдельной полной опорой; E21/E22/E30 сохраняют successful oracle. |
| `f24c6718b608d4cecf4620048c09bb21d44f463a` | Новая отдельная защита только `core/ffi/src/journal_loss_fixture.rs` и `core/ffi/src/journal_loss_tests.rs`: 13 поимённых A и три прежних O; исторический `63165e63ad96949960f25f372ec85eae3f76423f` не подменяется. После этого SHA оба файла защищены от изменений исполнителем. |
| `7437714138ed6e57c2e07865bc9e42975494060c` | Отдельная новая защита E08 только `core/ffi/src/r9b_tests.rs`: неизменный E07, строгий A с двумя попытками и самостоятельный здоровый snapshot-write контроль. Не заменяет f24c6718 или четыре прежние группы; этот файл защищён целиком. |
| `a9d09e08184bda13bef04e4adcd647166460fee8` | Отдельная новая защита E44: весь `core/ffi/src/r1_5_tests.rs`, включая самостоятельные A/O и локальную полную опись. Не заменяет E46/E08/loss или четыре прежние группы; этот файл защищён целиком. |

На исходном `7622e57754eedb0b40509c58fc2a05acb148fa1e` сравнение всех исторических групп давало пустой diff. В узком этапе меняются только две journal_loss-опоры, остальные группы и lib.rs остаются побайтово прежними относительно указанных полных SHA и f4e66e2 соответственно. Исторический 63165e6 нельзя объявить удовлетворённым отказом: доступность сознательно меняется в 13 строках, у каждого старого имени есть явный преемник. Новый тестовый SHA нельзя подставить до фактического коммита.

Нижние `core/sync/tests/r1_4_start_over.rs`, все существующие `core/sync/tests/r9b_*.rs` и `r9b_support/mod.rs`, `core/sync/tests/r9e_start_over.rs`, `r9e_stale_copies.rs`, `r9e_support/mod.rs`, `r9f_aside_folder.rs`, `core/sync/src/journal/store/r9b_tests.rs`, `r9f_tests.rs` остаются прежними: они проверяют явные Store/Journal/start_over/merge, не внешний startup. Library migration/integrity/recovery tests также не разрешены к правкам. Без изменений остаются другие FFI-тесты, в том числе r1_7 и scan_api.

Изготовитель `tools/journal_ffi_fixture_seed.rs:98–101` намеренно открывает отставшую SQL и ожидает restored_from_journal. После барьера этот путь получит A; не ослаблять барьер/driver. Историческую регенерацию выполнять на закреплённых ea7638f/f4e66e2; новый HEAD потребует отдельно согласованной test-only материализации и новой опоры изготовителя.

## Тесты (исходная матрица; отдельные опоры этапов перечислены выше)

### Индивидуальная матрица E01–E49

Каждая строка имеет один старый test и отдельные точные будущие имена с путями. GREEN/RED в колонке baseline — повторное выполнение существующего binary с прежними тестами; не исход новых ненаписанных тестов. A/H/P/O раскрыты выше, не заменяют предметные assertions строки.

#### `core/ffi/src/r1_4_tests.rs`

| ID | Прежнее имя | Действительный вход | Прежние утверждения | Точные будущие имена | Oracle / сохранённые предметные проверки | Baseline / решение |
|---|---|---|---|---|---|---|
| E01 | `core/ffi/src/r1_4_tests.rs::a_damaged_journal_snapshot_no_longer_locks_the_core` | Like + Road с entry; Compact после записи, последний byte snapshot XOR FF; SQL цела. | Ok; liked=true; playlists=[road]; items.len=1; один aside с точными damaged bytes. | `core/ffi/src/r1_4_tests.rs::damaged_snapshot_refuses_and_preserves_like_and_playlist_inputs_twice`<br>`core/ffi/src/r1_4_tests.rs::explicit_start_over_keeps_like_road_entry_and_damaged_snapshot` | A на прежнем входе, без aside/device renewal. Независимый H: нижний start_over сохраняет damaged bytes в одном aside; carried>0; после согласования mark/device открытие O, прежние like/Road/entry и полная проекция; повтор не создаёт aside. | GREEN; A |
| E02 | `core/ffi/src/r1_4_tests.rs::the_folder_copy_made_before_the_damage_is_read_and_not_overwritten` | Один like; before=mirror_copy до Compact и порчи snapshot, SQL цела. | Ok; новое mirror.name отличается от before.name; inspect(before).likes=1. | `core/ffi/src/r1_4_tests.rs::damaged_snapshot_refuses_and_preserves_pre_damage_mirror_inputs_twice`<br>`core/ffi/src/r1_4_tests.rs::completed_start_over_keeps_old_mirror_readable_under_its_old_name` | A сохраняет весь исходный набор и сохранённый before. Отдельный H: новое имя mirror, old name/content побайтово прежние, found.likes=1, повтор inspect без изменений. Старый тест не писал файл папки: доказательство прежнего no-overwrite — различие имён; файловый импорт не приписывать этому API. | GREEN; A |
| E03 | `core/ffi/src/r1_4_tests.rs::with_the_database_gone_too_the_folder_copy_brings_everything_back` | Like, Road и entry, сохранённый mirror; snapshot испорчен; db/WAL/SHM удалены. | Ok с пустым like; restore.merged=1; liked=true; playlists.len=1. | `core/ffi/src/r1_4_tests.rs::damaged_snapshot_without_sql_refuses_and_preserves_mirror_inputs_twice`<br>`core/ffi/src/r1_4_tests.rs::explicit_restore_on_empty_core_brings_like_and_playlist_back_once` | A не создаёт SQL. Независимый здоровый пустой Core: liked=false до явного restore, после merged=1, тот же like и Road/entry; повтор merged=0 без новых данных, соседи целы. Автоматический пустой start_over больше не заявляется. | GREEN; A |
| E04 | `core/ffi/src/r1_4_tests.rs::a_journal_from_a_newer_app_still_stops_the_core_and_stays_untouched` | Like, целый Compact; byte версии snapshot[4] += 1; device сохранён. | Storage; snapshot и device прежние; aside пуст. | `core/ffi/src/r1_4_tests.rs::a_journal_from_a_newer_app_still_stops_the_core_and_stays_untouched` | Сохранить прежнее имя и Storage, не A. Две попытки, исходные bytes/device и отсутствие aside; добавить полную inventory после каждой попытки, без ослабления исходных assertions. | GREEN; KEEP |
| E05 | `core/ffi/src/r1_4_tests.rs::after_starting_over_the_next_open_is_ordinary` | Like; Compact; повреждённый snapshot и целая SQL. | Первый report=(false,true,true); следующий journal_started_over=false, restored=false; like; один aside. | `core/ffi/src/r1_4_tests.rs::damaged_snapshot_refuses_without_automatic_start_over_report_twice`<br>`core/ffi/src/r1_4_tests.rs::completed_start_over_opens_ordinary_twice_with_the_carried_like` | Прежний повреждённый вход получает A дважды. Отдельный H после явного start_over/rebuild: два обычных report=(false,false,false), like, ровно один ранее созданный aside без новых. Первые true-флаги автоматического восстановления намеренно заменены A, не имитируются H. | GREEN; A |
| E06 | `core/ffi/src/r1_4_tests.rs::a_journal_started_over_with_nothing_to_carry_says_so` | Был like; Compact и порча snapshot; SQL удалена. | Ok; journal_started_over=true, restored_from_journal=false. | `core/ffi/src/r1_4_tests.rs::damaged_empty_carry_input_refuses_without_start_over_report_twice`<br>`core/ffi/src/r1_4_tests.rs::explicit_empty_start_over_carries_nothing_and_opens_ordinary` | A сохраняет отсутствие SQL и не создаёт pending. Отдельный нижний H с пустой валидной SQL: start_over возвращает carried=0, новая согласованная установка пуста и O. Автоматический started_over report отложен до явного recovery-решения. | GREEN; A |

#### `core/ffi/src/r9b_tests.rs`

| ID | Прежнее имя | Действительный вход | Прежние утверждения | Точные будущие имена | Oracle / сохранённые предметные проверки | Baseline / решение |
|---|---|---|---|---|---|---|
| E07 | `core/ffi/src/r9b_tests.rs::reads_keep_working_after_a_panic_when_the_journal_cannot_be_saved` | Исправный открытый Core; kept like; snapshot.tmp — каталог; panic_inside_the_lock; refused; убрать blocker; after. | Internal от паники; kept читается; после снятия blocker и reopen все kept/refused/after liked. | `core/ffi/src/r9b_tests.rs::reads_keep_working_after_a_panic_when_the_journal_cannot_be_saved` | Сохранить тест целиком и прежнее имя, включая refused из памяти после неуспешной записи и after. Это работа уже открытого Core, startup-A сюда не переносится. | GREEN; KEEP |
| E08 | `core/ffi/src/r9b_tests.rs::the_core_opens_with_a_damaged_tail_when_nothing_can_be_written` | Четыре подтверждённых like; третий tail-кадр повреждён по прежнему offset; snapshot.tmp — каталог. | Ok; первые два like=true; четвёртый like=false (прежняя потеря подтверждённой записи). | `core/ffi/src/r9b_tests.rs::damaged_third_tail_frame_with_snapshot_blocker_preserves_all_four_likes_twice`<br>`core/ffi/src/r9b_tests.rs::healthy_open_with_snapshot_write_blocker_keeps_all_four_confirmed_likes_readable` | A сохраняет SQL со всеми ЧЕТЫРЬМЯ like, весь повреждённый tail и каталог blocker. Отдельный здоровый Core открывается до blocker: все четыре читаются, отказ требующей snapshot записи имеет существующий Storage-контекст, снятие blocker позволяет дальнейшую запись/reopen; ни одного подтверждённого like не терять. | GREEN; A |

#### `core/ffi/src/api/r9e_tests.rs`

| ID | Прежнее имя | Действительный вход | Прежние утверждения | Точные будущие имена | Oracle / сохранённые предметные проверки | Baseline / решение |
|---|---|---|---|---|---|---|
| E09 | `core/ffi/src/api/r9e_tests.rs::a_copy_made_before_the_damage_does_not_bring_back_what_was_deleted_since` | old_installation: Kino like, Queen 5★, Road+Queen entry, дополнительный like и stale mirror; corrupt snapshot. | Ok/started_over; затем delete Road, clear rating, unlike; inspect.news=false; restore.merged=0; удаления не вернулись. | `core/ffi/src/api/r9e_tests.rs::damaged_snapshot_before_stale_copy_restore_refuses_twice`<br>`core/ffi/src/api/r9e_tests.rs::completed_start_over_does_not_restore_deleted_data_from_a_stale_copy` | A на том же corrupt входе. H с завершённым start_over и superseded: выполнить прежние три удаления, found.news=false, merged=0, нет Road/оценки/like; повтор restore=0, stale bytes и дополнительный like/соседи целы. | GREEN; A |
| E10 | `core/ffi/src/api/r9e_tests.rs::a_reinstall_that_restores_both_copies_leaves_the_deletions_in_place` | Та же старая установка/stale; corrupt; раньше open давал newer после трёх удалений. | Разные stale/newer.name; на новой установке оба порядка копий дают merged=1 и не возвращают Road/rating/like. | `core/ffi/src/api/r9e_tests.rs::damaged_snapshot_before_newer_mirror_creation_refuses_twice`<br>`core/ffi/src/api/r9e_tests.rs::completed_start_over_copies_keep_deletions_in_both_restore_orders` | A проверяет прежний повреждённый вход. newer для H получается только на отдельной завершённой нижней смене с superseded. В двух новых здоровых Core обе ориентации restore: merged=1, все три удаления и оставшийся like; повтор merged=0, точная проекция и исходные mirror bytes. | GREEN; A |
| E11 | `core/ffi/src/api/r9e_tests.rs::two_corruptions_in_a_row_keep_both_old_copies_aside` | Первая corrupt старая установка; после первой завершённой смены удалён Road и снят second mirror; вторая corrupt. | Два автоматических открытия; started_over; inspect(first,second).news=false; merged=0; Road отсутствует. | `core/ffi/src/api/r9e_tests.rs::both_damaged_snapshot_generations_refuse_and_preserve_inputs_twice`<br>`core/ffi/src/api/r9e_tests.rs::two_explicit_start_overs_leave_both_old_mirrors_superseded` | A отдельно для двух поколений: вход второго создаётся из самостоятельного H после первой явной смены, не успешным открытием первого A. H выполняет две явные нижние смены; обе старые mirror неизменны, news=false, merged=0, Road отсутствует и после повтора; все соседи целы. | GREEN; A |
| E12 | `core/ffi/src/api/r9e_tests.rs::the_old_copies_give_back_the_passports_of_tracks_missing_from_the_catalog` | z: Kino/Queen, like/5★, copy_z; c: только Queen, явный restore copy_z, copy_c; затем corrupt c. | Ok/(started_over && restored); Kino данные перенесены; rating Queen снята; новый Kino пока не связан; news=true; merged=1; liked=[Кукушка]; повтор (0,0). | `core/ffi/src/api/r9e_tests.rs::damaged_snapshot_with_missing_track_passports_refuses_twice`<br>`core/ffi/src/api/r9e_tests.rs::completed_start_over_imports_old_passports_without_resurrecting_ratings` | A сохраняет реальную c-SQL и corrupt snapshot. H переносит те же данные нижним start_over без отсутствующего в каталоге Kino passport; до restore Kino не связан, liked пуст; Queen rating=None. Restore copy_z/copy_c даёт news=true, merged=1, relink Kino и liked=[Кукушка]; Queen None; повтор (merged,relinked)=(0,0), liked прежний. | GREEN; A |
| E13 | `core/ffi/src/api/r9e_tests.rs::the_new_name_of_the_installation_is_whole_after_the_journal_started_over` | Like; device before; corrupt snapshot. | Ok; device != before; after парсится DeviceId; device.tmp отсутствует; started_over report. | `core/ffi/src/api/r9e_tests.rs::damaged_snapshot_refuses_without_renewing_device_twice`<br>`core/ffi/src/session.rs::tests::explicit_device_renewal_writes_a_whole_new_uuid` | A сохраняет прежний device без tmp. Отдельный session::tests вызывает существующий private renew_device на самостоятельной здоровой закрытой установке: другое целое UUID, совпадение возвращённого ID с файлом, нет device.tmp; подготовка H использует этот ID. Автоматический renewal/report не заявляется. | GREEN; A |

#### `core/ffi/src/api/r9f_tests.rs`

| ID | Прежнее имя | Действительный вход | Прежние утверждения | Точные будущие имена | Oracle / сохранённые предметные проверки | Baseline / решение |
|---|---|---|---|---|---|---|
| E14 | `core/ffi/src/api/r9f_tests.rs::a_fresh_installation_has_nothing_pending` | Действительно новый Scratch без источников и истории. | Ok; restore_pending=false. | `core/ffi/src/api/r9f_tests.rs::a_fresh_installation_has_nothing_pending` | Сохранить O и прежнее имя; обычный report и повторное открытие, pending=false. Не подменять новой установкой прежнюю историческую пустоту. | GREEN; KEEP |
| E15 | `core/ffi/src/api/r9f_tests.rs::a_journal_started_over_with_nothing_carried_stays_pending_until_restored` | lost_journal: один like + mirror; corrupt snapshot; SQL удалена. | Ok/started_over/pending; pending переживает reopen; restore.merged=1 снимает mark и после следующего reopen. | `core/ffi/src/api/r9f_tests.rs::lost_journal_refuses_without_creating_pending_until_restore_twice`<br>`core/ffi/src/api/r9f_tests.rs::explicit_pending_survives_reopen_until_a_real_restore` | A на прежнем lost_journal, новая mark не появляется. Независимый P: здоровый пустой Core и явно заданная mark; O/reopen без started_over, pending=true; настоящий mirror import merged=1, like возвращён, pending=false и после reopen; повтор restore=0, соседи целы. | GREEN; A |
| E16 | `core/ffi/src/api/r9f_tests.rs::a_journal_started_over_from_the_database_is_not_pending` | Ненулевой like в SQL; Compact и corrupt snapshot, SQL сохранена. | Ok/started_over; pending=false. | `core/ffi/src/api/r9f_tests.rs::damaged_snapshot_with_sql_refuses_without_automatic_pending_decision_twice`<br>`core/ffi/src/api/r9f_tests.rs::completed_start_over_from_nonempty_sql_has_no_pending_mark` | A не принимает решения о новой mark. H с carried>0 и завершённой lower-сменой: прежний like и вся проекция, pending=false, O дважды. started_over на внешнем открытии не выдумывается. | GREEN; A |
| E17 | `core/ffi/src/api/r9f_tests.rs::restoring_nothing_keeps_the_mark` | lost_journal и copy; после прежнего автоматического открытия inspect, empty restore, notes.txt=hello. | inspect.news=true; (nothing.merged,junk.merged,junk.unreadable)=(0,0,1); pending=true. | `core/ffi/src/api/r9f_tests.rs::lost_journal_before_empty_restore_refuses_twice`<br>`core/ffi/src/api/r9f_tests.rs::explicit_pending_survives_inspection_empty_restore_and_junk` | A отдельно сохраняет повреждённый вход. P сохраняет точные news и тройку (0,0,1), mark и projection/sentinels после каждой операции; повтор всего набора и reopen не снимают mark. | GREEN; A |
| E18 | `core/ffi/src/api/r9f_tests.rs::dismissing_clears_the_mark_and_may_be_repeated` | lost_journal; после прежнего открытия mark=true; два dismiss. | Оба dismiss успешны, pending=false и после reopen; без mark тоже нет ошибки. | `core/ffi/src/api/r9f_tests.rs::lost_journal_before_pending_dismissal_refuses_twice`<br>`core/ffi/src/api/r9f_tests.rs::explicit_pending_dismissal_is_repeatable_and_survives_reopen` | A сохраняет повреждённый набор, не создавая mark. P: pending=true до, два dismiss Ok, нет mark и после reopen; третий dismiss без mark Ok, все предметные данные/соседи неизменны. | GREEN; A |
| E19 | `core/ffi/src/api/r9f_tests.rs::the_mark_stays_out_of_the_journal_folder` | lost_journal; прежний open автоматически создавал restore-pending. | restore-pending у device — файл; внутри journal нет имён с pending. | `core/ffi/src/api/r9f_tests.rs::lost_journal_refuses_without_creating_a_pending_file_anywhere_twice`<br>`core/ffi/src/api/r9f_tests.rs::explicit_pending_stays_beside_device_outside_the_journal`<br>`core/ffi/src/session.rs::tests::explicit_pending_writer_places_mark_beside_device` | A: нигде не появляется новая mark. P: явно подготовленный файл у device, никакой pending в journal, projection цела. Отдельный session::tests вызывает private mark_restore_pending на здоровой установке и проверяет точный путь/bytes b"1", отсутствие tmp; не выдавать fs::write P за тест writer. | GREEN; A |
| E20 | `core/ffi/src/api/r9f_tests.rs::a_mark_that_cannot_be_written_does_not_stop_the_core` | lost_journal; restore-pending — каталог-blocker до open. | Ok/started_over, pending=false при неудаче writer. | `core/ffi/src/api/r9f_tests.rs::lost_journal_with_pending_directory_blocker_refuses_twice`<br>`core/ffi/src/session.rs::tests::pending_writer_failure_keeps_an_open_core_readable` | A сохраняет каталог-blocker целиком. В session::tests открыть здоровый Core ДО blocker, затем создать mark-каталог и вызвать существующий private writer: чтения/данные прежние, pending=false, tmp удалён, blocker цел; повтор writer без разрушения. Report остаётся O, прежний автоматический started_over заменён A. | GREEN; A |

#### `core/ffi/src/journal_loss_tests.rs`

| ID | Прежнее имя | Действительный вход | Прежние утверждения | Точные будущие имена | Oracle / сохранённые предметные проверки | Baseline / решение |
|---|---|---|---|---|---|---|
| E21 | `core/ffi/src/journal_loss_tests.rs::intact_compacted_journal_keeps_exact_data_twice` | Fixture::populated(AfterLatest,false), Fault::None; полноценные latest SQL+snapshot. | verify_twice([ordinary;2]), точный Snapshot и integrity. | `core/ffi/src/journal_loss_tests.rs::intact_compacted_journal_keeps_exact_data_twice` | O дважды со всеми прежними полями Snapshot, независимыми asserts подготовки и строгими reports; никакого допуска Err. | GREEN; KEEP |
| E22 | `core/ffi/src/journal_loss_tests.rs::intact_snapshot_and_newer_tail_keep_exact_data_twice` | Fixture::populated(BeforeLatest,false), Fault::None; старый snapshot + newer tail и latest SQL. | verify_twice([ordinary;2]), точные поздние данные/порядок/plays/settings и integrity. | `core/ffi/src/journal_loss_tests.rs::intact_snapshot_and_newer_tail_keep_exact_data_twice` | O дважды; сохранить snapshot+tail, точную проекцию, дубли/entry ID/позиции, reports и pending-проверку существующего oracle. | GREEN; KEEP |
| E23 | `core/ffi/src/journal_loss_tests.rs::damaged_snapshot_recovers_sqlite_data_and_preserves_input_twice` | AfterLatest,false; Fault::DamagedSnapshot, тот же последний byte XOR FF, SQL ненулевая. | GREEN: успешное восстановление; первый (false,true,true), второй ordinary; точный Snapshot; damaged bytes найдены в journal. | `core/ffi/src/journal_loss_tests.rs::damaged_snapshot_refuses_and_preserves_latest_sql_inputs_twice` | A: полные исходные bytes/inventory, повреждённый snapshot остаётся на исходном пути, SQL latest не меняется. Ненулевой Snapshot подтверждён до fault; после fault нормальный SQL-open запрещён. Прежний автоматический восстановительный report явно отменён. | GREEN; A |
| E24 | `core/ffi/src/journal_loss_tests.rs::missing_journal_directory_keeps_intact_sqlite_data_twice` | AfterLatest,false; MissingDirectory: journal перемещён в journal-saved-by-test, активного каталога нет. | RED: два успешных открытия должны были сохранить точный latest Snapshot; saved files целы. | `core/ffi/src/journal_loss_tests.rs::missing_journal_directory_refuses_and_preserves_latest_sql_inputs_twice` | A для того же отсутствия journal; не создавать его; SQL/latest и весь saved-каталог неизменны после каждой попытки. | RED; A |
| E25 | `core/ffi/src/journal_loss_tests.rs::empty_replacement_journal_keeps_intact_sqlite_data_twice` | AfterLatest,false; EmptyDirectory: старый journal сохранён отдельно, активный journal — пустой каталог. | RED: успешное сохранение latest Snapshot и исходных saved files. | `core/ffi/src/journal_loss_tests.rs::empty_replacement_journal_refuses_and_stays_empty_twice` | A; активный каталог остаётся существующим и пустым, SQL и journal-saved-by-test неизменны, никакого snapshot/tail/mark. | RED; A |
| E26 | `core/ffi/src/journal_loss_tests.rs::missing_compacted_snapshot_keeps_intact_sqlite_data_twice` | AfterLatest,false; MissingSnapshot: snapshot перемещён в snapshot-saved-by-test, хвост после Compact остаётся. | RED: Ok и точный latest Snapshot дважды; сохранённый snapshot цел. | `core/ffi/src/journal_loss_tests.rs::missing_compacted_snapshot_refuses_and_preserves_all_inputs_twice` | A; snapshot не появляется; SQL, оставшийся tail и saved snapshot точны; inventory фиксирует отсутствие и все каталоги. | RED; A |
| E27 | `core/ffi/src/journal_loss_tests.rs::missing_only_tail_keeps_intact_sqlite_data_twice` | Never,false; MissingTail: реально существующий единственный tail перемещён в tail-saved-by-test; snapshot не создавался. | RED: Ok и latest Snapshot дважды, исходный tail сохранён. | `core/ffi/src/journal_loss_tests.rs::missing_only_tail_refuses_without_creating_a_snapshot_or_tail_twice` | A на Never, не заменять вход Compact-вариантом; SQL и сохранённый tail точны, ни snapshot, ни новый tail не создаются. | RED; A |
| E28 | `core/ffi/src/journal_loss_tests.rs::missing_snapshot_with_newer_tail_keeps_intact_sqlite_data_twice` | BeforeLatest,false; MissingSnapshot, активен только newer tail с зависимостью от старого snapshot. | RED: успешное восстановление exact Snapshot, saved snapshot цел. | `core/ffi/src/journal_loss_tests.rs::missing_snapshot_with_newer_tail_refuses_and_preserves_all_inputs_twice` | A; неполный newer tail и latest SQL остаются прежними; saved snapshot цел; отсутствие snapshot сохраняется дважды. | RED; A |
| E29 | `core/ffi/src/journal_loss_tests.rs::missing_newer_tail_above_old_snapshot_keeps_latest_data_twice` | BeforeLatest,false; MissingTail: активен старый snapshot, SQL содержит поздние операции; newer tail сохранён отдельно. | RED: Ok и последние данные exact Snapshot вместо отката к snapshot. | `core/ffi/src/journal_loss_tests.rs::missing_newer_tail_above_old_snapshot_refuses_and_preserves_latest_sql_twice` | A; latest SQL, старый snapshot и saved newer tail побайтово прежние; tail не воссоздаётся и поздние операции не теряются. | RED; A |
| E30 | `core/ffi/src/journal_loss_tests.rs::new_empty_installation_stays_empty_without_recovery_twice` | Fixture::empty: новый Scratch; реальные пустые users/playlists/plays, settings по умолчанию. | Ok, ordinary дважды; pending=false в подготовке; точный пустой Snapshot. | `core/ffi/src/journal_loss_tests.rs::new_empty_installation_stays_empty_without_recovery_twice` | O с прежней строгой Fixture::empty и verify_twice; все пустые значения и ordinary reports сохраняются. | GREEN; KEEP |
| E31 | `core/ffi/src/journal_loss_tests.rs::lagging_sqlite_recovers_new_operations_from_snapshot_and_tail_twice` | BeforeLatest,false; rewind_database записывает прежние stale_database bytes, журнал остаётся latest snapshot+tail. | GREEN: catch-up Ok, restored report затем ordinary, latest Snapshot. | `core/ffi/src/journal_loss_tests.rs::lagging_sqlite_with_new_operations_refuses_and_preserves_both_versions_twice` | A: сохранить именно stale SQL и latest journal, не выполнять catch-up даже ради fixture. Независимые latest данные до rewind и оба различных SQL-набора подтверждены; доступное восстановление не заявлять. | GREEN; A |
| E32 | `core/ffi/src/journal_loss_tests.rs::lagging_sqlite_does_not_resurrect_deletions_from_newer_tail_twice` | BeforeLatest,true; rewind_database до unlike/rating removal/removed entry/deleted playlist; удаления в newer tail. | GREEN: restored затем ordinary, latest Snapshot без удалённых данных. | `core/ffi/src/journal_loss_tests.rs::lagging_sqlite_with_deletions_in_newer_tail_refuses_and_preserves_inputs_twice` | A: stale SQL, старый snapshot, newer tail с удалениями неизменны; прежние tombstone assertions подготовки и самостоятельных нижних merge не удалять. После отказа не утверждать восстановленный live Snapshot. | GREEN; A |
| E33 | `core/ffi/src/journal_loss_tests.rs::lagging_sqlite_does_not_resurrect_deletions_from_newer_snapshot_twice` | AfterLatest,true; rewind_database до удалений; latest snapshot содержит удаления, SQL отстаёт. | GREEN: восстановление/ordinary и exact Snapshot без воскрешения. | `core/ffi/src/journal_loss_tests.rs::lagging_sqlite_with_deletions_in_newer_snapshot_refuses_and_preserves_inputs_twice` | A на тех же stale SQL/latest snapshot bytes; сохранить подготовочные точные удаления и неизменные нижние tombstone/merge-тесты; отсутствие доступного recovery явно записано. | GREEN; A |
| E34 | `core/ffi/src/journal_loss_tests.rs::missing_tail_does_not_resurrect_unlike_removed_entry_or_deleted_playlist_twice` | BeforeLatest,true; MissingTail, SQL latest с unlike, снятой rating, удалёнными entry и Road 2. | RED: Ok и latest Snapshot без воскрешения, сохранённый tail цел. | `core/ffi/src/journal_loss_tests.rs::missing_tail_after_deletions_refuses_and_preserves_latest_sql_twice` | A: SQL с четырьмя видами удалений и новыми операциями не меняется; old snapshot и saved tail целы; поздние данные до fault проверены Snapshot. | RED; A |
| E35 | `core/ffi/src/journal_loss_tests.rs::missing_journal_keeps_deletions_and_new_operations_in_sqlite_twice` | AfterLatest,true; MissingDirectory, latest SQL со всеми поздними изменениями и удалениями. | RED: Ok и точный latest Snapshot; saved journal цел. | `core/ffi/src/journal_loss_tests.rs::missing_journal_after_deletions_refuses_and_preserves_latest_sql_twice` | A; активный journal отсутствует после обеих попыток, latest SQL и полный saved journal сохраняются. Удаления, plays/settings/позиции подтверждены до fault. | RED; A |
| E36 | `core/ffi/src/journal_loss_tests.rs::damaged_snapshot_does_not_resurrect_sqlite_deletions_twice` | AfterLatest,true; DamagedSnapshot; latest SQL содержит удаления и поздние операции. | GREEN: автоматический start_over/restored затем ordinary, exact Snapshot без воскрешения; damaged bytes сохранены. | `core/ffi/src/journal_loss_tests.rs::damaged_snapshot_after_deletions_refuses_and_preserves_latest_sql_twice` | A; latest SQL со всеми удалениями, повреждённый snapshot на прежнем пути и весь набор неизменны; прежний exact Snapshot остаётся в подготовке, автоматические recovery reports заменены отказом. | GREEN; A |

#### `core/ffi/src/session.rs`

| ID | Прежнее имя | Действительный вход | Прежние утверждения | Точные будущие имена | Oracle / сохранённые предметные проверки | Baseline / решение |
|---|---|---|---|---|---|---|
| E37 | `core/ffi/src/session.rs::tests::a_fresh_core_has_nothing_to_restore` | Новый Scratch без истории. | Ok; database_recovered=false, restored_from_journal=false; DATABASE/journal/DEVICE существуют. | `core/ffi/src/session.rs::tests::a_fresh_core_has_nothing_to_restore` | Сохранить прежнее имя и assertions; O/reopen, также journal_started_over=false, точные файлы и пустые данные. | GREEN; KEEP |
| E38 | `core/ffi/src/session.rs::tests::the_device_is_the_same_on_every_open` | Здоровая новая установка, закрыть и открыть ещё раз. | Одинаковые bytes device, trim.len=36. | `core/ffi/src/session.rs::tests::the_device_is_the_same_on_every_open` | Сохранить оба assertions и обычные открытия; не переносить поведение renew_device на этот контроль. | GREEN; KEEP |
| E39 | `core/ffi/src/session.rs::tests::the_same_files_open_once` | Первый здоровый Core удерживает lock; второй на том же каталоге. | Unavailable второго; после drop первого открывается. | `core/ffi/src/session.rs::tests::the_same_files_open_once` | Сохранить имя/сценарий; точный текст lock="core: the data dir is already open", нет inspection/startup-записей; после освобождения O. Неизменная journal_input защита уже проверяет полные bytes. | GREEN; KEEP |
| E40 | `core/ffi/src/session.rs::tests::user_data_survives_a_reopen` | Здоровый Core записал один like и закрыт. | После reopen like=true, restored_from_journal=false. | `core/ffi/src/session.rs::tests::user_data_survives_a_reopen` | Сохранить прежний O и оба assertions; никаких recovery-подготовок вместо него. | GREEN; KEEP |
| E41 | `core/ffi/src/session.rs::tests::a_deleted_database_comes_back_from_the_journal` | Один подтверждённый like; db/WAL/SHM удалены при сохранённых journal/device. | Ok; restored_from_journal=true; like=true. | `core/ffi/src/session.rs::tests::deleted_sql_with_remaining_device_and_journal_refuses_twice`<br>`core/ffi/src/session.rs::tests::explicit_rebuild_on_a_separate_healthy_fixture_keeps_the_confirmed_like` | A без создания SQL, journal/device точны. Самостоятельный H с нижним rebuild на отдельной копии и согласованной SQL: прежний like доступен через O; истинный report автоматического восстановления намеренно заменён A и остаётся будущим recovery-требованием. | GREEN; A |
| E42 | `core/ffi/src/session.rs::tests::a_corrupted_database_is_recovered_without_loss` | Один like; первые 4096 bytes SQL заменены DE, журнал/device целы. | Ok; database_recovered=true, restored_from_journal=true, like=true. | `core/ffi/src/session.rs::tests::corrupted_sql_header_refuses_without_quarantine_or_rebuild_twice`<br>`core/ffi/src/session.rs::tests::explicit_rebuild_on_a_separate_clean_database_keeps_the_confirmed_like` | A: повреждённая SQL не переименована/исправлена, все bytes целы, никакого карантина. H отдельно материализует journal в новую валидную SQL, O и like=true; это тест нижней операции/данных, не возврат из неоткрывшегося Core. | GREEN; A |
| E43 | `core/ffi/src/session.rs::tests::a_panic_mid_call_does_not_break_the_core` | Здоровый открытый Core: before like, panic_inside_the_lock, after like. | Internal; before и after liked. | `core/ffi/src/session.rs::tests::a_panic_mid_call_does_not_break_the_core` | Сохранить весь тест и прежнее имя, оба чтения и Internal. Механизм восстановления после poison внутри открытого Core этим этапом не меняется. | GREEN; KEEP |

#### `core/ffi/src/r1_5_tests.rs`

| ID | Прежнее имя | Действительный вход | Прежние утверждения | Точные будущие имена | Oracle / сохранённые предметные проверки | Baseline / решение |
|---|---|---|---|---|---|---|
| E44 | `core/ffi/src/r1_5_tests.rs::a_failed_migration_does_not_lock_the_person_out` | Последняя реальная схема с like, WAL отсутствует; bytes user_version в SQL offset 60 подменены на 1. | Ok; recovered/restored/like; один DATABASE.migration-failed-*; следующее открытие без recovery. | `core/ffi/src/r1_5_tests.rs::inconsistent_schema_header_refuses_without_migration_or_quarantine_twice`<br>`core/ffi/src/r1_5_tests.rs::healthy_compatible_schema_keeps_the_confirmed_like` | A для именно ложного user_version, без migration-failed aside и startup-записей. Самостоятельный O с корректной схемой сохраняет like; нормальные миграции 1–4 и нижний recovery остаются в неизменных library/corpus тестах. Автоматический карантин/report явно отменён. | GREEN; A |

#### `core/ffi/src/r1_12_tests.rs`

| ID | Прежнее имя | Действительный вход | Прежние утверждения | Точные будущие имена | Oracle / сохранённые предметные проверки | Baseline / решение |
|---|---|---|---|---|---|---|
| E45 | `core/ffi/src/r1_12_tests.rs::the_core_opens_without_waiting_for_the_check` | ПРЕЖНИЙ before_the_twentieth_launch(track,true): like+2000 файлов, launch 20; три дальние страницы FF. | Ok без проверки на пути open; database_recovered=false; like=true. | `core/ffi/src/r1_12_tests.rs::the_core_opens_without_waiting_for_the_check` | M101 сохранить полностью, в том числе damaged=true, объём/offset/bytes и исходный like. Не заменить на healthy. Если будущая инспекция блокирует эти дальние страницы до расписания — вернуть противоречие Astra, не править этот oracle. | GREEN; KEEP |
| E46 | `core/ffi/src/r1_12_tests.rs::damage_found_after_opening_is_repaired_on_the_next_open` | Исторически тот же damaged=true до open; check_integrity находил Damaged; затем следующее open автоматически ремонтировало. | Damaged; like читается до закрытия; следующий recovered/restored/like, NotDue и ещё один обычный запуск. | `core/ffi/src/r1_12_tests.rs::damage_detected_after_a_healthy_open_keeps_reads_working`<br>`core/ffi/src/r1_12_tests.rs::detected_damage_mark_refuses_next_open_without_repair_twice` | Самостоятельный detector: подготовить здоровый launch 20, открыть O, затем внести те же дальние-page bytes, check=Damaged, like читается. Зафиксировать .damaged и набор после detector/drop; два следующих open получают A с сохранённой меткой/источниками. M103 расписание/once остаются отдельным неизменным тестом; NotDue после автоматического ремонта не имитировать. | GREEN; A |
| E47 | `core/ffi/src/r1_12_tests.rs::the_check_runs_only_when_due_and_once` | before_the_twentieth_launch(track,false); исправный launch 20, затем launch 21. | Healthy затем NotDue в одном запуске; launch21 NotDue; DATABASE.damaged отсутствует. | `core/ffi/src/r1_12_tests.rs::the_check_runs_only_when_due_and_once` | M103 оставить с прежним именем, здоровым входом и всеми четырьмя assertions; не приписывать ему восстановление damaged входа. | GREEN; KEEP |

#### `core/ffi/src/api/online_api.rs`

| ID | Прежнее имя | Действительный вход | Прежние утверждения | Точные будущие имена | Oracle / сохранённые предметные проверки | Baseline / решение |
|---|---|---|---|---|---|---|
| E48 | `core/ffi/src/api/online_api.rs::tests::a_liked_online_track_is_back_right_after_a_damaged_database` | Реальный MIXG031, ids[1] liked (In My Dreams); первые 4096 SQL bytes DE. | Ok/database_recovered; liked=[In My Dreams] без scan. | `core/ffi/src/api/online_api.rs::tests::damaged_sql_with_a_liked_online_track_refuses_twice`<br>`core/ffi/src/api/online_api.rs::tests::explicitly_rebuilt_online_fixture_lists_the_liked_track_without_scanning` | A на прежнем SQL повреждении. H на отдельной копии: существующие lower rebuild/relink восстанавливают online passport/catalog и согласуют SQL/journal/device до open. O без scan/разрешения/сети показывает ровно In My Dreams сразу; повтор/reopen без дублей, соседи целы; автоматический recovery report не подделывать. | GREEN; A |
| E49 | `core/ffi/src/api/online_api.rs::tests::a_liked_online_track_comes_back_with_a_journal_from_the_backup` | M110/C4: новый каталог содержит только точную читаемую journal-копию от liked MIXG031; ни SQL, ни device. | Ok, restored_from_journal=true и liked=[In My Dreams] сразу без scan. | `core/ffi/src/api/online_api.rs::tests::confirmed_returned_online_journal_restores_liked_track_without_scan`<br>`core/ffi/src/api/online_api.rs::tests::confirmed_folder_copy_restores_liked_track_without_scan`<br>`core/ffi/src/api/online_api.rs::tests::cancelled_recovery_preserves_sources_and_can_resume`<br>`core/ffi/src/api/online_api.rs::tests::changed_recovery_source_requires_new_confirmation`<br>`core/ffi/src/api/online_api.rs::tests::recovery_restart_and_repeat_do_not_reimport_or_change_device`<br>`core/ffi/src/api/online_api.rs::tests::reinstallation_after_a_new_edit_returns_to_source_choice` | БЛОКЕР recovery API/отдельного решения: существующий точный CHOICE до выбора уже защищён c250c36. Сохранить старый тест/успешное предметное требование до согласованного преемника, не удалить ради GREEN. Без Core выбрать returned journal ИЛИ folder copy; после подтверждения новый UUID и прежний like без scan, отмена/перезапуск/подмена/повтор/новая переустановка. Все шесть будущих имён зарезервированы, не разрешены к написанию. | GREEN; BLOCKED |

### journal_loss: 13 смен доступности и три O

- **8 прежних RED → A:** E24–E29, E34–E35. Сохранены конкретные варианты AfterLatest/BeforeLatest/Never, отсутствие/пустой каталог и saved-by-test; fixture не открывает повреждённый набор ради подготовки.
- **2 прежних damaged-snapshot GREEN → A:** E23, E36. Сохраняются ненулевые latest SQL и ровно те XOR FF bytes; прежний первый report=(false,true,true) и последующий ordinary больше не обещаются.
- **3 прежних lagging-SQL GREEN → A:** E31–E33. Сохраняется именно rewind_database с прежним stale SQL, latest snapshot/tail и удалениями; запрещено чинить вход перед oracle.
- **3 O остаются:** E21, E22, E30; `verify_twice` не становится допускающим Err и не перестаёт проверять Snapshot/report/integrity. Snapshot сохраняет users/all_users, playlists, items, entries, plays, settings; прежние независимые проверки ID, дублей, порядка и удалений остаются в `populated`.

Старые 13 восстановительных assertions после fault не притворяются доступным API: pre-fault точная проекция + post-fault bytes означают сохранность, не восстановление. Tombstones/passports/superseded дополнительно защищены самостоятельными H и неизменными нижними тестами; это не основание объявлять пользователя вышедшим из A.

### M101/M103 и обнаружение после открытия

E45 оставляет прежний damaged вход ДО open. Самостоятельный detector E46 повреждает те же дальние страницы ПОСЛЕ корректного открытия, на очереди launch20; `check_integrity=Damaged` и чтение прежнего like проверяются до закрытия. Оригинальные bytes/метка для следующего A фиксируются только после штатного завершения detector/drop. Если cache/WAL делает такую инъекцию невидимой, не разрешать Healthy/любой исход: остановиться и согласовать test-only воспроизведение. E47 сохраняет Healthy → NotDue → launch21 NotDue и отсутствие .damaged. Автоматическое исправление, recovery-флаги и NotDue именно после ремонта из старого E46 не являются доказанными H/P: они отложены.

### M110/C4 — обязательный открытый блокер

Точный до-выбора отказ — уже существующий `CoreError::Unavailable` с `Требуется выбрать копию для восстановления библиотеки.` в `startup_preflight_tests::m110_returned_snapshot_and_tail_without_sql_or_device_requires_choice_twice`; неизменный c250c36 также защищает источники. Это не новый утверждённый `ChoiceRequired` тип/API. Никаких публичных новых сигнатур здесь не предлагается.

E49 остаётся неснятым успешным предметным требованием: до подтверждения нет рабочей библиотеки и нет молчаливого импорта; без открытого Core доступны returned readable journal и выбранная folder copy. В двух подтверждённых ориентациях нужен новый целый UUID, точный like In My Dreams сразу без scan/разрешения, исходники целы до подтверждения; повтор не импортирует заново и не меняет UUID. Отмена сохраняет источники и допускает возобновление; изменение выбранного источника требует нового подтверждения; перезапуск не теряет выбор/стадию; новая переустановка после новой правки возвращает выбор и не обещает глобальную свежесть старой копии. Нельзя превращать это в бессрочную блокировку.

Открытый API recovery, Android достижимость и точные возобновляемые состояния пока не утверждены в границах этого этапа. Поэтому шесть будущих имён E49 только обозначают требуемые oracle, файлы не редактируются, старый успешный test не удаляется. Барьер нельзя сливать с противоречивым E49 как «ожидаемым RED»: сначала отдельное решение, согласованный oracle/реализация восстановления и GREEN всего workspace. Ни этот docs-коммит, ни H/P не закрывают M110/C4.

## Проверки

Для текущего docs-only задания выполняются только `git diff --check`, сверка исходных 49+16 строк и области diff. Приведённые далее команды — сохранённый план прежних test-only этапов от 2026-12-28; этот раздел не назначает новые сборки или проверки кода.

### Выполнено в предыдущем docs-only этапе

1. Git HEAD/ветка/worktree и чистота исходников проверены; полные SHA опор получены из Git, все перечисленные группы защиты дают пустой diff. Единственный новый tracked-кандидат — этот документ.
2. Машинно извлечены 49 имён старой матрицы из `journal-startup-guard.md:742–825`, сверены с функциями Git-основы и E01–E49. Состав тот же 36+13; нет дубликатов, пропусков или расширения старого списка. Отличие от старой матрицы — теперь точные будущие имена, исходы 13 journal_loss, отдельные H/P/private tests, точный allowlist и явный E49-блокер; старые 49 не удалены и не заменены другим перечнем.
3. Для baseline повторно исполнен существующий FFI test-binary соседнего worktree с тем же чистым source HEAD f4e66e2; запуск из назначенного worktree, только 49 точных имён, `--exact --test-threads=1`. Собственная сборка не выполнялась; переиспользован готовый артефакт, это свежий runtime-прогон, не новая компиляция. SHA256 исполнявшегося binary: `c0a97473311edc3027e49167267b358c7db586f987e58cd60b92c8107a10a1ed`. Получено **41 passed / 8 failed / 0 ignored / 199 filtered**, exit 101, 9.66 s. Все восемь отказов — E24–E29/E34–E35; остальные 41 GREEN, включая прежние несовместимые 2 damaged/3 lagging GREEN. Лог `/tmp/journal-ffi-expectations-baseline.log`, поимённый JSON `/tmp/journal-ffi-expectations-baseline.json` — временные локальные доказательства, не новые репозиторные файлы.
4. Полные fmt/clippy/workspace не запускались повторно для одной документации. Сводка 209 GREEN/39 RED всего FFI и 3 SQL GREEN из предыдущего этапа принадлежит координатору/Astra; здесь её свежим полным прогоном не объявляем.
5. Автоматическая проверка E-таблицы прошла: 49 точных старых строк, 77 уникальных будущих обозначений (включая 13 сохраняемых и шесть заблокированных E49), правильные пути/cfg(test)-области; исходный порядок совпал. `git diff --check` чистый; перед коммитом проверяется также staged diff.

Воспроизводимый запуск существующего binary (путь — внешний build-artifact, исходники не меняются):

```bash
python3 - <<'PYBASE'
from pathlib import Path
import re, subprocess
binary = "/home/puflik/src/Plinth-journal-ffi-schema-tests/core/target/debug/deps/plinth_ffi-a3b826c7ab2fad9e"
doc = Path("docs/work/journal-ffi-expectations.md").read_text()
rows = [line for line in doc.splitlines() if re.match(r"^\| E\d\d \|", line)]
old = [re.findall(r"`([^`]+)`", row)[0].split("::")[-1] for row in rows]
listed = subprocess.check_output([binary, "--list"], text=True)
all_names = re.findall(r"^(.*): test$", listed, re.M)
names = []
for name in old:
    found = [full for full in all_names if full.split("::")[-1] == name]
    assert len(found) == 1, (name, found)
    names.extend(found)
assert len(names) == len(set(names)) == 49
raise SystemExit(subprocess.run([binary, "--exact", "--test-threads=1", *names]).returncode)
PYBASE
```

При следующей проверке исходников/нового тестового коммита собрать из `core/` назначенного worktree:

```bash
CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 cargo +1.98.1 test --locked --offline -p plinth-ffi --lib -- --test-threads=1
cargo +1.98.1 fmt --all -- --check
CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 cargo +1.98.1 clippy --locked --offline -p plinth-ffi --lib --tests -- -D warnings
```

### Будущий полный цикл вне действующего узкого назначения

1. Координатор и Astra max проверяют этот план, особенно H/P согласованность, M101 и E49. Затем письменно разрешают точный test-only allowlist; если меняется опора, повторить inventory/старые исходы по Git и запуску.
2. Планировщик создаёт отдельные тестовые файлы/существующие test-only модули из allowlist, не production; согласованным строкам присваивает именно E-имена и сохраняет все остальные assertions/подключения. Самостоятельные сценарии разделены на тесты, документация не содержит inline-тестов. Отдельный коммит тестов с полным SHA, поимённые старые/новые runtime-исходы, проверка условий H/P и сохранности всех неизменных групп; ещё одно Astra max до кода.
3. Только после этого отдельное узкое production-задание. Исполнитель не меняет тесты. После реализации все совместимые старые/новые сценарии GREEN и `cargo +1.98.1 test --workspace --locked --offline`, `cargo +1.98.1 clippy --workspace --all-targets --locked --offline -- -D warnings`, `cargo +1.98.1 fmt --all -- --check` GREEN. Если полный workspace/Android не проверен, это ограничение явно сохраняется.
4. На каждой опоре сравнить защищённые файлы и подключения с полными SHA; новый journal_loss сравнивается с новой отдельно утверждённой защитой, а исторический diff 63165e6 документируется поимённо. Нельзя считать старые 39 отказов допуском реализации. Не снимать E49/другие противоречия и не считать их разрешёнными игнорами.

Настоящие append/sync/SQL-commit/rename-crash и recovery/Android не доказаны текущим статическим корпусом. Полные нетривиальные восемь доменов, обе ориентации расхождений, committed WAL и schemas1–4 остаются дополнительной неизменной защитой; логическое равенство не доказывает causal-эквивалентность/глобальную свежесть. Новые crash/recovery проверки — отдельный этап с явным решением, не неявное расширение этого allowlist.

## Готово, когда

- Все E01–E49 полны и машинно сверены с текущей Git-основой; A/H/P/O не подменяют друг друга.
- Явно сохранены три journal_loss O, 13 поимённых отказных преемников, все предметные API-проверки, M101/M103, R9б и неизменные опоры.
- M110/C4 отмечен незакрытым блокером с двумя источниками/подтверждением/отменой/повтором, не выдан за GREEN.
- Этап E08 содержит ровно документ и r9b-файл; E07/`block_snapshots` и все прежние опоры побайтово целы. До/после реально исполнены 2/3 R9б: прежние оба GREEN; затем E07/здоровый контроль GREEN, A ожидаемо runtime RED с двумя попытками. Полный E08 SHA закреплён отдельным docs-коммитом; перед production — независимое Astra max.

## Остановиться и написать, если

Нужен новый production/recovery API, решение об источнике или ослабление барьера; M101 не проходит с исходной порчей; H/P требует Ok на A либо не согласует SQL/journal/device; подтверждённые like теряются; требуется правка неизменной защиты/driver/подключений. Две неуспешные проверки после одной попытки исправления — стоп и отчёт, без обхода assertions. E49 блокирует завершённую startup-реализацию до отдельного recovery-решения.

## Отчёт исполнителя

### E46/M102, 2026-12-29 — отчёт реализации

Фактический исполнитель: `gpt-6.1-sol`, `high`; окна координатора 74%/12%, разрешение Sol действует, подагентов нет. Основа `6afed63cca78507897f1f645cdd9fc336aff29c7`. До кода координатор независимо подтвердил адресный runtime RED (`/tmp/plinth-m102-baseline/before.log`) и все 254 исхода полного FFI (`/tmp/plinth-m102-baseline/ffi.log`: 204 PASS/50 FAIL).

В `Core::open_at` после успешного root-lock и до `device()` добавлен `symlink_metadata` для `library.db.damaged`: любой существующий тип даёт точный `Unavailable`; лишь NotFound пропускает прежнее открытие; остальные ошибки идут через существующий `io_error`/Storage. Метка не читается/не снимается, repair/device/pending не запускаются. По прямому уточнению координатора исправлены только два rustdoc-комментария `open`/`check_integrity`, обещавшие ремонт по метке. Test-модуль не изменён. Имя метки связано с существующей константой `DATABASE`. Логи и исходные снимки: `/tmp/plinth-m102-sol-nbqcgt_y`.

Финальная проверка после уточнения `DATABASE`: e46: exit 0, 6.281s; ffi: exit 101, 50.684s; fmt: exit 0, 0.349s; clippy: exit 0, 2.652s. Адресный E46 A выполнен с `--exact --test-threads=1 --nocapture`: оба открытия возвращают точный отказ, полная опись неизменна. Полный FFI: 205 PASS/49 прежних FAIL из 254; `comparison.log` подтверждает одинаковый набор всех имён и ровно одну смену `r1_12_tests::detected_damage_mark_refuses_next_open_without_repair_twice` с FAILED на ok. Все остальные 253 исхода совпали с `/tmp/plinth-m102-baseline/ffi.log`, включая GREEN detector/E45/E47/lock/здоровые reopen/E49. Ожидаемые 49 RED не исправлялись; M110 и доступное восстановление не объявляются готовыми.

Все полные прежние опоры, корпус/изготовитель, подключения, `lib.rs`, test-модуль session/16bde1f и online_api/51232b2 побайтово сохранены; весь исторический документ вместе с 49+16 строками неизменен вне этой вставки отчёта. `protection.log` и `git diff --check` PASS. Первая вспомогательная проверка отчёта неверно нормализовала пустые разделители; выполнена единственная коррекция только `/tmp`-скрипта, повторная строгая побайтовая проверка PASS; production и protected tests ради проверки не менялись.

Exact argv/cwd/env/exit/duration/output: `/tmp/plinth-m102-sol-nbqcgt_y/run.py`, отдельные `e46/ffi/fmt/clippy.json` и `.log`; Rust 1.98.1, cwd `core/`, `CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0`, собственные worktree target и TMPDIR. Прогон полного FFI: `cargo +1.98.1 test --locked --offline -p plinth-ffi --lib -- --test-threads=1`; fmt: `cargo +1.98.1 fmt -p plinth-ffi -- --check`; строгий Clippy: `cargo +1.98.1 clippy --locked --offline -p plinth-ffi --all-targets -- -D warnings`.

Локальный коммит включает только два назначенных файла через `git commit --only -F`; без AI-подписи. Push/main/merge/rebase/release не выполняются. Требуется независимое Astra max ревью финального кода; граф отстаёт до конца волны.



### Постоянная пара E46, 2026-12-28 — назначение до кода

- **Допуск / модель:** принятое независимое `gpt-6-astra`, `max`, ревью `journal-e46-probe-review-20261228.md:25–конец` основного клона; назначение координатора. Назначенный и фактический планировщик `gpt-6.1-sol`, `xhigh`; окна 13%/33% переданы координатором, без подагентов. Граф отстаёт; query уже выполнен координатором, основания сверяются с Git. Прочитаны AGENTS/README/AGENT_ROLES/TEMPLATE и ограниченные CODEX/задание; применён rust-testing.
- **Вход / решение:** каждый из `damage_detected_after_a_healthy_open_keeps_reads_working` и `detected_damage_mark_refuses_next_open_without_repair_twice` создаёт собственные Scratch/TrackId. Неизменный `before_the_twentieth_launch(..., false)` готовит like и 2 000 catalog-файлов; здоровый Core launch20 требует три startup-флага false, like=true, отсутствие метки. До fault check не вызывается. После open записать только 12 288 FF в `[length - 4096 * 6, length - 4096 * 3)`, проверить прежнюю длину и вывести фактический диапазон. Не менять PRAGMA/cache, WAL/SHM, страницы/схему ради исхода.
- **Detector / инварианты:** настоящий check требует ровно Damaged, тот же Core читает like; детектор сам создаёт обычную непустую `.damaged`. После штатного drop проверить неизменные bytes метки и снять рекурсивную опись всех относительных путей/типов, пустых каталогов и bytes. Исключить лишь обычный корневой `lock`; каталог/ссылку lock сохранять, symlink не обходить, ошибки чтения — ошибки теста. Опись включает SQL/WAL/SHM, device, journal, marker, aside/quarantine, pending/tmp и новые файлы.
- **A / oracle:** второй тест самостоятельно повторяет всю подготовку detector/drop и фиксирует одну исходную опись до следующего открытия. Ровно две последовательные попытки того же Core::open без восстановления требуют `CoreError::Unavailable` с текстом `Невозможно определить актуальные данные библиотеки. Доступные исходные файлы сохранены.` Каждая сравнивается с одной исходной описью, включая marker bytes. Ошибочный Ok сначала закрыть; расхождения и ошибки описи собирать, вторую попытку выполнять обязательно, итог утверждать после обеих. Не принимать любой Err/Storage. Между fault и отказами никаких дополнительных Database/Journal/Core open, repair/rebuild/compaction или удаления метки, кроме внутреннего read-only detector и двух назначенных попыток.
- **Проверки / готово:** сохранить принятую baseline-тройку ссылками на `/tmp/plinth-e46-probe-z640qes7/baseline-*.log`. Из `core/`, Rust 1.98.1, debug=0, выполнить четыре полных exact-имени отдельно, detector повторить вторым независимым процессом; argv `cargo +1.98.1 test --locked --offline -p plinth-ffi --lib <полное имя> -- --exact --test-threads=1 --nocapture`. Ожидается GREEN E45/E47/detector и содержательный runtime RED A после обеих попыток; compile/setup failure не засчитывать. Проверка формата только новых фрагментов, строгий scoped Clippy FFI и git diff --check; workspace/Android не назначены. Логи текущего этапа: `/tmp/plinth-e46-protected-wwxrw3eb`.
- **Остановка / фиксация:** Healthy/NotDue/Storage вместо Damaged, потеря like/метки, нарушение сохранённых E45/E47 или воспроизводимости — стоп с отчётом Astra без подбора порчи/oracle; неожиданный build/check failure допускает одну коррекцию, повторный — стоп. Ожидаемый A-RED не исправлять production-кодом. Первый отдельный коммит содержит только задание и тесты; следующий docs-only фиксирует полный защитный SHA без самоссылки, `git commit --only -F <файл>` без AI-подписи. Push оставлен координатору. Новая пара требует независимого Astra max до production; E49/M110 остаются открытыми.

#### Промежуточные факты постоянной E46

Подготовительный скрипт до записи теста остановился на неверном guard предположенного импорта `crate::error::CoreError`; сборка не запускалась и runtime не начинался. Первый fragment fmt-check показал переносы новых строк и лишнюю конечную пустую строку. Единственная корректирующая попытка: использован существующий `plinth_types::CoreError`, отформатирован только новый fragment; повторный fragment fmt-check exit=0. Вход и oracle не менялись, исходные E45/E47 не форматировались. Дальнейший неожиданный build/check failure означает стоп.

Начальный HEAD и ветка подтверждены: `da0dc81f48b1815e917e03b54db74283a53c2700`, `work/journal-ffi-expectations`; рабочее дерево чистое. Назначение записано до правки test-only кода; исходные bytes теста и задания сохранены в `/tmp/plinth-e46-protected-wwxrw3eb` для независимой проверки.

#### Остановка постоянной E46 до runtime

Фактически `gpt-6.1-sol`, `xhigh`, без подагентов. В `r1_12_tests.rs` заменён только прежний E46 и комментарий модуля: самостоятельные detector/A тесты используют локальный общий рецепт healthy-open → fault → Damaged → тот же like → detector mark → drop → inventory. A собирает обе попытки и сравнивает каждую с одной исходной описью; закрывает ошибочный Ok до сравнения. Ни production/API, ни зависимости/подключения не менялись.

После единственной коррекции подготовительного guard/нового fragment повторный вспомогательный check остановился: `/tmp/plinth-e46-protected-wwxrw3eb/check-protection.py:13`, `assert len(rows(old_task)) == 49`. Проверяющий скрипт ошибочно искал `| Edd |` во всём исходном документе: обнаружено 65 строк (49 матрицы плюс 16 прежнего отчёта loss). Это сбой самого guard, не доказанное изменение матрицы и не содержательный RED приложения. Исправление guard и продолжение проверок не выполнялись по лимиту попыток; требуется отдельное назначение координатора/Astra. Предшествующие assertions того же скрипта подтвердили побайтовые imports, scanned/before_the_twentieth_launch, E45 и E47; следующие проверки 49 строк, шести прежних групп, lib.rs и полного allowlist этим запуском не достигнуты. Точный итоговый diff просмотрен: только два разрешённых файла.

**Не подтверждено:** компиляция новой пары; GREEN новых detector/E45/E47; повторный detector с отдельным Scratch; фактические две A-попытки и их изменения файлов; строгий scoped Clippy. Cargo не запускался вообще, baseline runtime RED новой A-пары не получен; это не принятая защита и не разрешение production. Fragment rustfmt после локальной коррекции exit=0; исходные E45/E47 не форматировались. Git diff --check после остановки runtime-checks и перед первым коммитом exit=0.

**Принятая прежняя baseline-тройка:** `r1_12_tests::the_core_opens_without_waiting_for_the_check`, `r1_12_tests::damage_found_after_opening_is_repaired_on_the_next_open`, `r1_12_tests::the_check_runs_only_when_due_and_once`; каждый exit=0, 1 passed / 0 failed / 0 ignored / 248 filtered. Точные прежние логи `/tmp/plinth-e46-probe-z640qes7/baseline-the_core_opens_without_waiting_for_the_check.log`, `/tmp/plinth-e46-probe-z640qes7/baseline-damage_found_after_opening_is_repaired_on_the_next_open.log`, `/tmp/plinth-e46-probe-z640qes7/baseline-the_check_runs_only_when_due_and_once.log` и argv `/tmp/plinth-e46-probe-z640qes7/baseline-results.json`; здесь заново не исполнялись. Их принятое независимое Astra max ревью не распространяется на непроверенную постоянную пару.

**Локальный коммит теста и задания:** `d507849963d8ff89ee5a9e0243ea699dee6cf69d`; содержит ровно два разрешённых файла. Этот последующий docs-only коммит фиксирует полный SHA без самоссылки и без изменения других опор. Push не выполнялся.

Текущие артефакты: `/tmp/plinth-e46-protected-wwxrw3eb/assignment.json`, `original-task.md`, `original-r1_12_tests.rs`, `new-e46.rs`, `preparation-failure.log`, `fmt-fragment.log`, `fmt-fragment-correction.log`, `fmt-fragment-final.log`, `check-protection.py`, `protection.log`. Фактически выполнены подготовительный script/fragment fmt и `python3 /tmp/plinth-e46-protected-wwxrw3eb/check-protection.py`; содержательный runtime RED не заявляется. Независимое Astra max постоянной пары, полный workspace/Android/CI, E49/M110 и recovery остаются непроверенными. Коммиты только локальные, push не назначен.

### Отдельная проверка постоянной E46, 2026-12-28 — новое назначение

Назначенный и фактический проверяющий: `gpt-6.1-sol`, `xhigh`, окна координатора 21%/35%, без подагентов. Начальный чистый HEAD `1002d62d3ba0c0d99b56ca79e22f1776db6bc464`, ветка `work/journal-ffi-expectations`; зафиксированный исходник E46 `d507849963d8ff89ee5a9e0243ea699dee6cf69d`. Это отдельное назначение координатора только на исполнение проверок и отчёт после предыдущего стопа; история стопа выше сохранена.

Координатор независимо подтвердил причину guard: 49 строк раздела индивидуальной матрицы и 16 отдельных результатов E21–E36. Все 65 сверены побайтово на da0dc81/d507849/1002d62 вместе с E07/E08, E45/E47 и 56 тестами. Новых правок guard или исходников нет и не разрешено. Менять только этот документ; production, все source-файлы, прежние опоры, строки матрицы и чужие изменения не затрагивать.

По принятому Astra max назначению `journal-e46-probe-review-20261228.md:33–36` выполнить из `core/` четыре полных exact-имени отдельно и повторить detector вторым независимым процессом; Rust 1.98.1, --locked --offline, debug=0, --test-threads=1 --nocapture. Ожидается GREEN E45/E47/detector и содержательный runtime RED A после обеих попыток; любой неожиданный build/test/check failure — стоп без правок кода. Затем адресный строгий Clippy FFI, git diff --check, один локальный docs-only коммит --only -F; push не назначен. Логи нового этапа `/tmp/plinth-e46-verify-c5trg6jr`, TMPDIR `/tmp/plinth-e46-verify-c5trg6jr/scratch`; target остаётся собственным `core/target` назначенного worktree. Прежний fragment fmt GREEN относится к неизменному новому коду; повторное форматирование не назначено.

#### Результаты отдельной проверки E46

Координатор отдельно проверил `cargo +1.98.1 fmt -p plinth-ffi -- --check` на d507849: обнаружены 10 различий только в новой части E46 из-за `core/rustfmt.toml`; лог `/tmp/plinth-e46-check-6QRhq2Cs/fmt.log`. Прежний standalone fragment fmt GREEN не доказывает соответствие проектному rustfmt. Эти правки данным назначением запрещены и оставлены отдельному этапу после результатов runtime.

Назначенные пять test-процессов и scoped Clippy завершены без неожиданных build/test-сбоев; поправок guard или исходников нет. Каждый точный test-filter выполнил один тест, 249 filtered, 0 ignored. Компиляция новой пары успешна (первый E45 test-profile 3.23s); последующие test-процессы использовали тот же готовый артефакт, каждый runtime действительно выполнен. Полный workspace не запускался.

| Полное имя / запуск | Exit | Runtime | Итог / точный лог |
|---|---:|---:|---|
| `r1_12_tests::the_core_opens_without_waiting_for_the_check` | 0 | 1.90s | GREEN, 1 passed; `/tmp/plinth-e46-verify-c5trg6jr/E45.log` |
| `r1_12_tests::the_check_runs_only_when_due_and_once` | 0 | 1.86s | GREEN, 1 passed; `/tmp/plinth-e46-verify-c5trg6jr/E47.log` |
| `r1_12_tests::damage_detected_after_a_healthy_open_keeps_reads_working`, процесс 1 | 0 | 1.76s | GREEN, 1 passed; `/tmp/plinth-e46-verify-c5trg6jr/detector-1.log` |
| `r1_12_tests::damage_detected_after_a_healthy_open_keeps_reads_working`, процесс 2 | 0 | 1.96s | GREEN, 1 passed; `/tmp/plinth-e46-verify-c5trg6jr/detector-2.log` |
| `r1_12_tests::detected_damage_mark_refuses_next_open_without_repair_twice` | 101 | 2.00s | ожидаемый содержательный runtime RED, 1 failed после ОБЕИХ попыток; `/tmp/plinth-e46-verify-c5trg6jr/A.log` |

Оба detector-процесса используют независимые Scratch и TrackId: `plinth-core-01a2bdf2-c4e8-7773-b663-f28264d7c32d` / `01a2bdf2-c4e8-7773-b663-f28300fe12d2` и `plinth-core-01a2bdf2-cc36-77a2-b70c-991fda11cf29` / `01a2bdf2-cc36-77a2-b70c-99202cd4c99a`. A имеет третий независимый набор: `plinth-core-01a2bdf2-d45e-7500-ba68-fa0a38c97e4d` / `01a2bdf2-d45e-7500-ba68-fa0b4849ceba`. Все Scratch находились в указанном TMPDIR. Во всех трёх рецептах launch20 дал `(false,false,false)`, liked_before=true, marker_before=false; затем запись 12 288 FF в `[2072576,2084864)` при неизменной длине SQL 2 097 152. Настоящий detector вернул `Ok(Damaged)`, тот же Core прочитал liked_after=true; обычная непустая метка содержит 32 bytes `database disk image is malformed`, bytes сохранены после drop.

После каждого detector/drop опись включает корень/каталог journal, device=36 bytes, snapshot=26, tail=150, SQL=2 097 152 и marker=32. WAL/SHM отсутствуют в наблюдаемой описи после штатного закрытия; код их не удаляет. Для A эта опись снята до следующего открытия; ни дополнительного Database/Journal/Core open, ни ремонта входа тестом нет. Исключён лишь корневой обычный lock; сравниваются все типы/пути/bytes, symlink не обходятся.

Обе назначенные A-попытки действительно выполнены без восстановления входа: `open #1: Ok(Core), closed, inventory_exact=false` и `open #2: Ok(Core), closed, inventory_exact=false`. После каждого ошибочный Core закрыт до capture; сравнение с ОДНОЙ исходной описью показало изменённые bytes `library.db` (теперь 249 856 bytes), исчезнувшую `library.db.damaged`, новый `library.db.corrupt-1798483139603` (2 097 152 bytes). Device/journal и их bytes не отличаются. Второе открытие видит уже изменённый первым набор, но проверяется относительно оригинала; поэтому обнаруживает те же три расхождения. Итоговый assert после двух попыток сообщает оба `expected Unavailable, actual Ok(Core)` и все шесть расхождений. Это ожидаемый RED существующего авторемонта, не compile/setup-сбой и не допуск исправлять production.

Точные argv, cwd `/home/puflik/src/Plinth-journal-ffi-expectations/core`; environment для всех Cargo-команд: `CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0`, `CARGO_TARGET_DIR=/home/puflik/src/Plinth-journal-ffi-expectations/core/target`, `TMPDIR=/tmp/plinth-e46-verify-c5trg6jr/scratch`:

```bash
cargo +1.98.1 test --locked --offline -p plinth-ffi --lib r1_12_tests::the_core_opens_without_waiting_for_the_check -- --exact --test-threads=1 --nocapture
cargo +1.98.1 test --locked --offline -p plinth-ffi --lib r1_12_tests::the_check_runs_only_when_due_and_once -- --exact --test-threads=1 --nocapture
cargo +1.98.1 test --locked --offline -p plinth-ffi --lib r1_12_tests::damage_detected_after_a_healthy_open_keeps_reads_working -- --exact --test-threads=1 --nocapture
# отдельный второй процесс, независимые Scratch/TrackId
cargo +1.98.1 test --locked --offline -p plinth-ffi --lib r1_12_tests::damage_detected_after_a_healthy_open_keeps_reads_working -- --exact --test-threads=1 --nocapture
cargo +1.98.1 test --locked --offline -p plinth-ffi --lib r1_12_tests::detected_damage_mark_refuses_next_open_without_repair_twice -- --exact --test-threads=1 --nocapture
cargo +1.98.1 clippy --locked --offline -p plinth-ffi --all-targets -- -D warnings
```

Clippy GREEN, exit=0, 2.00s Cargo-profile (`/tmp/plinth-e46-verify-c5trg6jr/clippy.log`). Обёртка `python3 -u /tmp/plinth-e46-verify-c5trg6jr/run-checks.py`, exit=0; принимает ожидаемый test exit=101 только у A, остальные exit=0. Все argv/коды/wall-time/log paths сохранены также в `results.json`; `assignment.json` фиксирует назначение и фактическую модель. Исходный `r1_12_tests.rs` не изменён относительно `d507849963d8ff89ee5a9e0243ea699dee6cf69d` (git diff пуст). Весь diff от начального 1002d62 содержит только этот документ, git diff --check exit=0. Локальный docs-only коммит --only -F без push; полный SHA сообщает Git после фиксации, самоссылки нет.

**Ограничения / следующий допуск:** известные 10 проектных fmt-различий не исправлялись; прежний стоп и ошибочный guard не переписаны. Постоянная пара требует отдельной назначенной правки форматирования и независимого Astra max ревью итоговой опоры до production. CI/full workspace/Android, настоящие process-kill/power-loss, устойчивость marker на отключении питания и другие SQLite/платформы не испытывались; recovery и E49/M110 остаются открытыми.


### Проектное форматирование постоянной E46, 2026-12-28 — отдельное назначение

Назначенный и фактический планировщик `gpt-6.1-sol`, `xhigh`, окна координатора 30%/36%, без подагентов. Начальный чистый HEAD `5a3dd43a32e43ad1933addf7da0b41c73b2416df`, тот же worktree/ветка. Координатор отдельно разрешил ровно одну форматирующую коррекцию нового E46: из `core/` выполнить `rustfmt +1.98.1 --config-path ./rustfmt.toml ffi/src/r1_12_tests.rs`; результат должен совпасть по cmp с `/tmp/plinth-e46-check-6QRhq2Cs/approved-rustfmt.rs`. Разрешены только этот документ и форматирование новой части `core/ffi/src/r1_12_tests.rs`; остальные источники/защиты, 49 исходных строк матрицы и 16 результатов E21–E36 неизменны. Назначение записано до правки.

Затем проектный `cargo +1.98.1 fmt -p plinth-ffi -- --check`, прежние пять точных test-процессов и адресный строгий Clippy FFI на итоговом файле; ожидаем GREEN E45/E47/detector дважды и содержательный runtime RED A после обеих попыток. Любой неожиданный сбой — стоп/отчёт без других правок. Логи `/tmp/plinth-e46-format-fbkr3e4w`, собственный target прежнего worktree, TMPDIR `/tmp/plinth-e46-format-fbkr3e4w/scratch`. Первый локальный коммит --only -F содержит тест+задание; следующий docs-only фиксирует полный защитный SHA. Историю не переписывать, push не назначен. Предыдущий runtime и история стопа сохраняются; независимое Astra max итоговой опоры остаётся обязательным до production.

#### Итог проектного форматирования E46

Назначенное форматирование выполнено ровно одной командой, exit=0; `cmp` с одобренным `/tmp/plinth-e46-check-6QRhq2Cs/approved-rustfmt.rs` exit=0. `cargo +1.98.1 fmt -p plinth-ffi -- --check` GREEN, exit=0. Просмотренный diff теста содержит только 10 форматирующих изменений новой части E46; E45/E47 и их подготовка побайтово прежние, другие исходники не менялись. Логи: `/tmp/plinth-e46-format-fbkr3e4w/fmt-apply.log`, `cmp-approved.log`, `fmt-check.log`; точные argv/коды — `format-results.json` того же корня.

| Полное имя / запуск итогового файла | Exit | Runtime | Итог / лог в `/tmp/plinth-e46-format-fbkr3e4w/` |
|---|---:|---:|---|
| `r1_12_tests::the_core_opens_without_waiting_for_the_check` | 0 | 1.81s | GREEN, `E45.log` |
| `r1_12_tests::the_check_runs_only_when_due_and_once` | 0 | 1.83s | GREEN, `E47.log` |
| `r1_12_tests::damage_detected_after_a_healthy_open_keeps_reads_working`, процесс 1 | 0 | 1.88s | GREEN, `detector-1.log` |
| `r1_12_tests::damage_detected_after_a_healthy_open_keeps_reads_working`, процесс 2 | 0 | 1.79s | GREEN, `detector-2.log` |
| `r1_12_tests::detected_damage_mark_refuses_next_open_without_repair_twice` | 101 | 1.96s | ожидаемый содержательный runtime RED, `A.log` |

Каждый test-процесс выполнил ровно один тест, 249 filtered, 0 ignored. Все три независимые подготовки detector/A сохранили `(false,false,false)`, исходный like=true, отсутствие marker до fault; после open записаны ровно 12 288 FF в `[2072576,2084864)` при SQL 2 097 152 bytes. Настоящий check=Damaged, чтение того же like и detector-marker=32 bytes подтверждены; marker bytes сохраняются после drop. Два самостоятельных detector Scratch имеют разные ID `01a2bdf5-f254-7490-b82b-1d8e6c5b1c90` и `01a2bdf5-fa1f-70bd-a2b6-2b7f28e387f6`; третий A Scratch `01a2bdf6-019c-74b1-806f-48a4be6f2547`.

Обе A-попытки выполнились и вернули `Ok(Core), closed, inventory_exact=false`. После каждой против одной исходной описи выявлены: SQL изменён на 249 856 bytes, marker исчез, создан `library.db.corrupt-1798483347752` длиной 2 097 152 bytes. Device/journal bytes неизменны. Итоговый assert после двух попыток, без восстановления входа между ними, сохранил ожидаемый RED авторемонта; compile/setup-сбоев нет. Строгий `cargo +1.98.1 clippy --locked --offline -p plinth-ffi --all-targets -- -D warnings` GREEN, exit=0 (`clippy.log`).

Пять точных test argv совпадают с предыдущим отдельным этапом; все выполнялись из назначенного `core/` с `--locked --offline`, `--exact --test-threads=1 --nocapture`, debug=0, собственным `core/target` и новым TMPDIR `/tmp/plinth-e46-format-fbkr3e4w/scratch`. Полные argv, exit и wall-time записаны в `results.json`; обёртки `run-format-and-checks.py` и `run-checks.py` того же корня завершились exit=0. Изменены только разрешённые тест/задание; исходные 49+16 строк не тронуты. Git diff --check exit=0. Итоговый тест+задание фиксируются отдельным локальным коммитом; полный защитный SHA следует отдельным docs-only коммитом без самоссылки и без push. Предыдущая d507849 остаётся исторической опорой до форматирования; E08/loss и четыре прежние группы сохраняются. Независимое Astra max окончательной опоры ещё требуется; production/CI/full workspace/Android, crash/power-loss и E49/M110 этим этапом не закрываются.


**Закреплённая итоговая опора E46:** `1a17fe534adcab06e4b2c8bf996ba8fcbd2fb514` — локальный коммит отформатированного `core/ffi/src/r1_12_tests.rs` и задания. Полный SHA записан этим последующим docs-only коммитом; тест побайтово на опоре, старые 49+16 строк и прежние защиты сохранены. Публикация оставлена координатору.

### Изолированный эксперимент E46, 2026-12-28 — назначение до запуска

- **Основа:** `f69dfca6411d38ee8fa20d8d1f8c24f48f2c633d`, текущий чистый HEAD `work/journal-ffi-expectations` до этого docs-only этапа; новой постоянной тестовой опоры нет.
- **Откуда / допуск до эксперимента:** независимый `gpt-6-astra`, `max`, `docs/work/journal-e08-review-20261228.md:142–209` основного клона; назначение координатора только на эти условия. Фактически `gpt-6.1-sol`, `xhigh`, без подагентов; окна 75%/27% переданы координатором.
- **Цель / решение:** подтвердить runtime-видимость прежней порчи после здорового двадцатого `Core::open`, сохранив три startup-флага false, исходный like и нетронутые три старых r1_12-теста.
- **Файлы:** в настоящем worktree только этот документ; в уникальном `/tmp/plinth-e46-probe-*/repo/` из `git archive` основы только ДОПИСАТЬ самостоятельный `probe_e46_damage_after_open_is_detectable` и локальные помощники к `core/ffi/src/r1_12_tests.rs`. Артефакты/логи/patch остаются внутри того же временного корня; build-каталоги не копируются. Все production, постоянные тесты, подключения, зависимости, матрица E01–E49 и прочие документы не меняются.
- **Инварианты:** отдельный Scratch, прежний like и 2 000 catalog-файлов через прежний `before_the_twentieth_launch(..., false)`; до fault не вызывать `check_integrity`, метки нет. Только после здорового open записать FF ровно в `[length - 4096 * 6, length - 4096 * 3)`, длиной `4096 * 3`. Без PRAGMA/cache, удаления WAL/SHM, переоткрытия Core или ручного создания .damaged.
- **Oracle / готово, когда:** настоящий `check_integrity` ровно `Damaged`, тот же Core читает like, детектор создаёт обычную непустую .damaged; после drop сохраняются bytes метки и опись db/WAL/SHM/journal/device. После fault нет дополнительных Database/Journal/Core open, кроме внутреннего read-only соединения check_integrity. Будущие A не исполняются.
- **Проверки:** сначала поимённо три старых r1_12-теста в нетронутой временной копии, затем два отдельных точных прогона нового probe с независимыми Scratch; Rust `1.98.1`, `--locked --offline`, `CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0`, свой target внутри временного корня. Точный фильтр: `r1_12_tests::probe_e46_damage_after_open_is_detectable -- --exact --test-threads=1 --nocapture`. Итоговая проверка `git diff --check`; локальный коммит `-F` только документа, push координатору.
- **Остановка:** любой Healthy/NotDue/Storage вместо Damaged, потеря like, отсутствие метки, расхождение условий или невоспроизводимость — отчёт Astra без подбора порчи/oracle; неожиданная ошибка сборки допускает одну исправительную попытку. Общие workspace/Android не назначены. Этот исследовательский этап не меняет поведение приложения: отдельный постоянный RED-тест не создаётся, три старых baseline и временный probe документируют только эксперимент; это не реализация барьера и не допуск новой пары detector/A.

#### Промежуточные результаты E46

Временный корень `/tmp/plinth-e46-probe-z640qes7`, материализован `git archive --format=tar f69dfca6411d38ee8fa20d8d1f8c24f48f2c633d` без build-каталогов; Rust `rustc 1.98.1 (48a229cea 2026-09-01)`, Cargo `1.98.1 (797e8a9bc 2026-08-05)`. Все артефакты и Scratch направлены внутрь корня через `CARGO_TARGET_DIR` и `TMPDIR`.

В нетронутой временной копии три отдельные baseline-команды завершились exit=0: `r1_12_tests::the_core_opens_without_waiting_for_the_check` (2.46s), `r1_12_tests::damage_found_after_opening_is_repaired_on_the_next_open` (3.12s), `r1_12_tests::the_check_runs_only_when_due_and_once` (3.29s); каждый результат — 1 passed / 0 failed / 0 ignored / 248 filtered out. Первый заново собрал lib-test за 1m07s; исходный r1_12 перед append побайтово совпал с основой.

Первый запуск нового probe остановился ДО runtime: exit=101, E0382 `borrow of moved value: name`, временный `r1_12_tests.rs:214`; строка inventory передавала String в `dir.0.join(name)`, одновременно форматируя имя. Используется единственная разрешённая исправительная попытка: только `join(&name)`; вход, порча и oracle не меняются. Исходный код и этот лог сохраняются отдельно во временном корне; успешный runtime ещё не заявлен.

#### Команды и окружение E46

Cwd cargo-команд: `/tmp/plinth-e46-probe-z640qes7/repo/core`. Для всех запусков environment:

```text
CARGO_TARGET_DIR=/tmp/plinth-e46-probe-z640qes7/target
TMPDIR=/tmp/plinth-e46-probe-z640qes7/scratch
CARGO_PROFILE_DEV_DEBUG=0
CARGO_PROFILE_TEST_DEBUG=0
```

Материализация выполнена Python `tempfile.mkdtemp(prefix='plinth-e46-probe-')`, `repo.mkdir()`, затем subprocess `git archive --format=tar f69dfca6411d38ee8fa20d8d1f8c24f48f2c633d` из настоящего worktree в `baseline.tar` временного корня и `tarfile.open(...).extractall(repo, filter='data')`. `target`, `scratch`, `evidence` созданы там же. Никаких build-каталогов не переносилось; до сборки `repo/core/target` отсутствовал. Фактические запуски-обёртки: `python3 /tmp/plinth-e46-probe-z640qes7/run-baseline.py`, затем `python3 /tmp/plinth-e46-probe-z640qes7/run-probe.py` (первая сборка exit=101) и тот же `run-probe.py` после единственной коррекции (два независимых успешных процесса).

Точные cargo argv baseline, по одной команде на нетронутой копии:

```bash
cargo +1.98.1 test --locked --offline -p plinth-ffi --lib r1_12_tests::the_core_opens_without_waiting_for_the_check -- --exact --test-threads=1 --nocapture
cargo +1.98.1 test --locked --offline -p plinth-ffi --lib r1_12_tests::damage_found_after_opening_is_repaired_on_the_next_open -- --exact --test-threads=1 --nocapture
cargo +1.98.1 test --locked --offline -p plinth-ffi --lib r1_12_tests::the_check_runs_only_when_due_and_once -- --exact --test-threads=1 --nocapture
```

Точный argv каждого нового запуска (оба после коррекции — отдельные cargo-процессы):

```bash
cargo +1.98.1 test --locked --offline -p plinth-ffi --lib r1_12_tests::probe_e46_damage_after_open_is_detectable -- --exact --test-threads=1 --nocapture
```

Для первого независимого runtime `PLINTH_E46_EVIDENCE_ROOT=/tmp/plinth-e46-probe-z640qes7/evidence/run-1`, для второго `/tmp/plinth-e46-probe-z640qes7/evidence/run-2`. Предварительное форматирование затронуло лишь добавляемый sidecar: `rustfmt +1.98.1 --edition 2024 --config newline_style=Unix /tmp/plinth-e46-probe-z640qes7/probe.rs`, exit=0. Затем оригинальные bytes `r1_12_tests.rs` от основы сохранены как `original-r1_12_tests.rs`; к файлу в repo дописан следующий код. Ни одна прежняя строка не менялась.

#### Полный окончательный временный probe E46

Это только добавление к `core/ffi/src/r1_12_tests.rs` временной копии; используются прежние imports, Scratch, `scanned` и `before_the_twentieth_launch`. Код не переносится в настоящую ветку и не становится постоянной защитой.

```rust
fn probe_e46_preserve_tree(
    base: &std::path::Path,
    source: &std::path::Path,
    destination: &std::path::Path,
    inventory: &mut Vec<String>,
) {
    fs::create_dir_all(destination).unwrap();
    let mut entries: Vec<_> = fs::read_dir(source).unwrap().map(Result::unwrap).collect();
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for entry in entries {
        let path = entry.path();
        let relative = path.strip_prefix(base).unwrap().display();
        let metadata = fs::symlink_metadata(&path).unwrap();
        if metadata.is_dir() {
            inventory.push(format!("directory {relative}"));
            probe_e46_preserve_tree(base, &path, &destination.join(entry.file_name()), inventory);
        } else {
            assert!(
                metadata.file_type().is_file(),
                "unexpected file type: {relative}"
            );
            inventory.push(format!("file {relative} bytes={}", metadata.len()));
            fs::copy(&path, destination.join(entry.file_name())).unwrap();
        }
    }
}

#[test]
fn probe_e46_damage_after_open_is_detectable() {
    let dir = Scratch::new();
    let track = TrackId::new();
    before_the_twentieth_launch(&dir, track, false);
    let core = Core::open(dir.path()).unwrap();
    let report = core.startup_report().unwrap();
    let flags = (
        report.database_recovered,
        report.restored_from_journal,
        report.journal_started_over,
    );
    let liked_before = core.user_data(track).unwrap().liked;
    let database = dir.0.join(DATABASE);
    let marker = dir.0.join(format!("{DATABASE}.damaged"));
    println!("scratch={} track={track}", dir.0.display());
    println!(
        "startup_flags={flags:?} liked_before={liked_before} marker_before={}",
        marker.exists()
    );
    assert_eq!(flags, (false, false, false));
    assert!(liked_before);
    assert!(!marker.exists());

    let length = fs::metadata(&database).unwrap().len();
    let offset = length.checked_sub(4096 * 6).unwrap();
    let end = offset + 4096 * 3;
    println!(
        "fault length={length} offset={offset} end_exclusive={end} bytes={}",
        4096 * 3
    );
    {
        let mut file = fs::OpenOptions::new().write(true).open(&database).unwrap();
        file.seek(SeekFrom::Start(offset)).unwrap();
        file.write_all(&[0xFF; 4096 * 3]).unwrap();
    }
    assert_eq!(fs::metadata(&database).unwrap().len(), length);

    let outcome = core.check_integrity();
    println!("check_integrity={outcome:?}");
    assert_eq!(outcome.unwrap(), IntegrityOutcome::Damaged);
    let liked_after = core.user_data(track).unwrap().liked;
    println!("liked_after={liked_after}");
    assert!(liked_after, "the same open core keeps the original like");
    let metadata = fs::symlink_metadata(&marker).unwrap();
    assert!(metadata.file_type().is_file());
    assert!(metadata.len() > 0);
    let marker_bytes = fs::read(&marker).unwrap();
    println!(
        "detector_marker_bytes={} hex={marker_bytes:02x?}",
        marker_bytes.len()
    );
    drop(core);

    assert_eq!(fs::read(&marker).unwrap(), marker_bytes);
    let evidence = std::path::PathBuf::from(std::env::var_os("PLINTH_E46_EVIDENCE_ROOT").unwrap());
    let saved = evidence.join(dir.0.file_name().unwrap());
    assert!(!saved.exists(), "every probe needs independent evidence");
    fs::create_dir_all(&saved).unwrap();
    fs::write(saved.join("damaged.bytes"), &marker_bytes).unwrap();
    let mut inventory = Vec::new();
    for name in [
        DATABASE.to_owned(),
        format!("{DATABASE}-wal"),
        format!("{DATABASE}-shm"),
        "journal".to_owned(),
        "device".to_owned(),
    ] {
        inventory.push(format!("exists {name}={}", dir.0.join(&name).exists()));
    }
    probe_e46_preserve_tree(&dir.0, &dir.0, &saved.join("state"), &mut inventory);
    let inventory = inventory.join("\n") + "\n";
    fs::write(saved.join("inventory.txt"), &inventory).unwrap();
    println!(
        "after_drop_inventory:\n{inventory}evidence={}",
        saved.display()
    );
}
```

Изначальная отформатированная версия отличалась ровно одним `dir.0.join(name).exists()` вместо `dir.0.join(&name).exists()` в inventory; иных исправлений не было. Она не исполнилась: compiler E0382, `borrow of moved value: name`, строка 214, exit=101. Сохранены `probe-initial.rs`, `probe-initial.patch`, `probe-build-failure-1.log` и `probe-build-failure-1.json`. После единственной разрешённой коррекции новая сборка прошла за 2.06s; повторная cargo-команда закончила стадию сборки за 0.08s и действительно заново выполнила тест с новым Scratch.

#### Точные наблюдения E46

| Прогон | Независимый Scratch / TrackId | Поимённый исход |
|---|---|---|
| 1 | `scratch/plinth-core-01a2bd6c-f38e-716a-97a8-d3aadaf34ef9`; track `01a2bd6c-f38e-716a-97a8-d3abccbf5d50` | `r1_12_tests::probe_e46_damage_after_open_is_detectable ... ok`, exit=0, 1 passed / 0 failed / 0 ignored / 249 filtered out, runtime 1.83s |
| 2 | `scratch/plinth-core-01a2bd6c-fb20-77f7-a074-26552d7ab28d`; track `01a2bd6c-fb20-77f7-a074-2656479b1975` | то же точное имя `... ok`, exit=0, 1 passed / 0 failed / 0 ignored / 249 filtered out, runtime 1.80s |

Оба Scratch внутри указанного временного корня, с нуля подготовлены прежним `before_the_twentieth_launch(&dir, track, false)`, исходный like плюс 2 000 catalog-файлов. У обоих здоровый launch20: startup `(database_recovered=false, restored_from_journal=false, journal_started_over=false)`, `liked_before=true`, `.damaged` отсутствует. `check_integrity` до fault не вызывался.

В ОБОИХ случаях SQL длиной ровно `2097152` bytes. Только ПОСЛЕ здорового открытия записаны ровно `12288` FF bytes: offset `2072576 = 2097152 - 4096 * 6`, half-open диапазон `[2072576, 2084864)`. Длина файла после fault прежняя. Ни страницы, ни объём, ни схема не подбирались; PRAGMA/cache не менялись; WAL/SHM не удалялись; Core не переоткрывался.

В ОБОИХ случаях настоящий `core.check_integrity()` вывел ровно `Ok(Damaged)`; тот же Core после проверки прочитал `liked_after=true`. Детектор создал обычный непустой `library.db.damaged`, symlink_metadata file_type.is_file=true, 32 bytes. Содержимое bytes в обоих случаях ASCII `database disk image is malformed`, hex `6461746162617365206469736b20696d616765206973206d616c666f726d6564`. После штатного `drop(core)` bytes метки остались прежними, сохранены отдельно в `damaged.bytes` и внутри сырой копии всего синтетического набора `state/`.

Опись после drop у обоих одинаковая (длины в bytes); отсутствующие WAL/SHM — наблюдение после штатного закрытия, ручного удаления не было:

```text
exists library.db=true
exists library.db-wal=false
exists library.db-shm=false
exists journal=true
exists device=true
file device bytes=36
directory journal
file journal/snapshot bytes=26
file journal/tail bytes=150
file library.db bytes=2097152
file library.db.damaged bytes=32
file lock bytes=0
```

Сохранённые наборы:

- `/tmp/plinth-e46-probe-z640qes7/evidence/run-1/plinth-core-01a2bd6c-f38e-716a-97a8-d3aadaf34ef9/`;
- `/tmp/plinth-e46-probe-z640qes7/evidence/run-2/plinth-core-01a2bd6c-fb20-77f7-a074-26552d7ab28d/`.

В каждом лежат `damaged.bytes`, `inventory.txt`, `state/`. Дополнительная проверка исключительно сырыми filesystem reads подтвердила у обеих копий длину SQL `2097152`, ровно FF во всём `[2072576,2084864)`, одинаковые 32 bytes `damaged.bytes` и `state/library.db.damaged`. После fault не было дополнительных Database/Journal/Core open, кроме внутреннего read-only соединения `check_integrity`; filesystem inventory/copy не открывали их через API. Будущие два A не выполнялись.

Полные логи и артефакты только в `/tmp/plinth-e46-probe-z640qes7/`: `manifest.json`, `baseline.tar`, три `baseline-<старое имя>.log`, `baseline-results.json`, `run-baseline.py`, `run-probe.py`, `probe.rs`, `probe.patch`, исходная версия/ошибка выше, `probe-run-1.log`, `probe-run-2.log`, `probe-results.json`, `probe-format.log`, `original-r1_12_tests.rs`, `target/`, `scratch/`, `evidence/`. Проверка всех regular файлов archive относительно временного repo нашла ровно одно изменение: `core/ffi/src/r1_12_tests.rs`; старый файл целиком остался его побайтовым префиксом.

#### Итог и ограничения E46

Воспроизводимость заданного detector доказана дважды в этой среде на заданном SHA; все три старых baseline GREEN. Начальная ошибка компиляции и единственная коррекция явно сохранены. Постоянные тесты, production, зависимости и 49 строк матрицы прежние; нового тестового SHA нет. Для документации вместо искусственного RED выполнена проверка формата/согласованности; временный probe исследует текущее поведение, поэтому runtime RED ему не заявляется.

Нужен следующий независимый `gpt-6-astra`, `max`, по этому конкретному доказательству. Новая постоянная пара E46 detector/A, её защитный SHA и реализация требуют отдельного узкого назначения; этот результат их не разрешает. Общие workspace/Android/CI, будущие A, recovery API, process-kill/power-loss не проверялись. E45/M101 и E47/M103 не менялись; E49/M110 остаются неснятыми блокерами. Push оставлен координатору. Проверки `python3 /tmp/plinth-e46-probe-z640qes7/check-report.py`, `git diff --exit-code f69dfca6411d38ee8fa20d8d1f8c24f48f2c633d -- core` и `git diff --check` прошли. Проверено 49/49 строк именно индивидуальной матрицы, все 65 E-строк всего документа и точное совпадение полного inline probe с временным `probe.rs`; в настоящем worktree меняется только этот документ. Первый текстовый verifier ошибочно ожидал 49 E-строк во всём документе и получил AssertionError: там также повторены 16 исторических результатов; строки старой/новой версии были одинаковы 65/65. Исправлена только область подсчёта verifier до раздела индивидуальной матрицы; эксперимент, его условия и исходы не менялись. Script и окончательный вывод — `check-report.py`, `check-report.log` внутри временного корня. Локальный docs-only коммит выполняется через `git commit -F /tmp/plinth-e46-probe-z640qes7/commit-message.txt`; его полный SHA сообщает Git координатору без самоссылки внутри файла. Push оставлен координатору.


### Изолированный E08, 2026-12-28 — работа планировщика

- Отдельный коммит E08-защиты и задания: `7437714138ed6e57c2e07865bc9e42975494060c`, родитель `15f02cbdacca3f3ec2abaddcd3b1127e993fd522`, ровно два разрешённых файла. Этот последующий docs-коммит записывает полный SHA; diff r9b-файла от E08-опоры пуст, оба loss-файла остаются на f24c6718. Независимое Astra max новой опоры ещё требуется; публикация проверяется по Git, production не разрешён.
- Фактически `gpt-6.1-sol`, `xhigh`; назначенные модель/effort совпадают, подагентов нет. Worktree/ветка проверены, чистая исходная точка `15f02cbdacca3f3ec2abaddcd3b1127e993fd522`; чужие изменения не затрагиваются. Окна координатора 10%/17%, разрешение Sol действует.
- Прочитаны AGENTS/README/AGENT_ROLES/TEMPLATE, CODEX:35–45 и весь допуск Astra max `journal-loss-16-review-20261228.md:56–71` основного клона. До исходников вызван основной graphify query; граф отстаёт, не обновлялся; решение сверено с Git/текущим кодом. Применены git-workflow/rust-testing/tdd-workflow, без production.
- До изменений свежий runtime двух прежних R9б на Rust 1.98.1: `reads_keep_working_after_a_panic_when_the_journal_cannot_be_saved` GREEN; `the_core_opens_with_a_damaged_tail_when_nothing_can_be_written` GREEN. Итог **2 passed / 0 failed / 0 ignored / 246 filtered**, exit 0. Лог `/tmp/e08-before.log`; это baseline исходных тестов до внесения защиты E08.
- Добавлены только два преемника E08 и локальные inventory/refusal helpers. Опись не использует защищённый private fixture и не открывает SQL после fault; E07 и `block_snapshots` не редактировались. Ошибочный Ok закрывается до inventory, обе попытки реально выполнены и сравнены с единственной исходной описью.
- Свежая компиляция новой защиты успешна. После: E07 `reads_keep_working_after_a_panic_when_the_journal_cannot_be_saved` GREEN; новый `healthy_open_with_snapshot_write_blocker_keeps_all_four_confirmed_likes_readable` GREEN; новый `damaged_third_tail_frame_with_snapshot_blocker_preserves_all_four_likes_twice` ожидаемо runtime RED. Итог **2 passed / 1 failed / 0 ignored / 246 filtered**, exit 101. A: **open #1 Ok(Core), closed / inventory_exact=false / library.db bytes changed; open #2 Ok(Core), closed / inventory_exact=false / library.db bytes changed**. Ни первая потеря, ни неверный Ok не пропустили вторую попытку. Лог `/tmp/e08-after.log`.
- Здоровый контроль действительно прошёл panic → Internal → poison-repair/compact → чтение четырёх → snapshot-write Storage. Фактический Storage: `journal: write snapshot: Is a directory (os error 21)`; assert требует существующий префикс `journal: write snapshot: `, OS-хвост не фиксирует. Четыре подтверждённых like прочитаны до blocker, после паники, после Storage, после снятия blocker, после успешного нового like и после reopen; успешный новый like также прочитан до/после reopen.
- Начальный fmt обнаружил только порядок двух новых std-импортов; единственная корректировка — перестановка импортов. Повторный `cargo +1.98.1 fmt --all -- --check` GREEN. Неожиданных runtime/compile падений нет; ожидаемый A-RED не исправлялся production-правками. Строгий scoped Clippy GREEN, exit 0. Первый проверяющий скрипт опор ошибочно считал строки прежнего отчёта частью 49-строчной матрицы; его единственное исправление ограничило подсчёт разделом матрицы, повторная проверка GREEN; сами 49 строк не менялись.

#### Команды и опоры E08

Точные свежие команды из `/home/puflik/src/Plinth-journal-ffi-expectations/core`; перед изменениями команда test без `--nocapture`, после — с ним, тот же фильтр исполнил ровно три R9б. Fmt — финальный повтор после единственной перестановки импортов. Статические проверки exit 0; только ожидаемый A даёт test exit 101.

```bash
# до изменений: два прежних GREEN
CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 cargo +1.98.1 test -p plinth-ffi --lib --offline --locked r9b_tests:: -- --test-threads=1
# после: неизменный E07 GREEN, здоровый E08 GREEN, отказной E08 runtime RED
CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 cargo +1.98.1 test -p plinth-ffi --lib --offline --locked r9b_tests:: -- --test-threads=1 --nocapture
cargo +1.98.1 fmt --all -- --check
CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 cargo +1.98.1 clippy -p plinth-ffi --all-targets --offline --locked -- -D warnings
# cwd=/home/puflik/src/Plinth-journal-ffi-expectations
python3 /tmp/e08-check-protection.py
git diff --check
```

Пустые diff проверены по всем четырём прежним группам и их cfg(test)-подключениям: `b91a1a80d6fe37ff834dd1aec26318769dfd0c6c`, `c250c368e8e6be75544724b3e69e335b44756aa4`, `9971b103b6d0e15be826ec1bb10e4ed36ccc9487`, `ea7638f5498d93cf0e8aafa2a1809a0d59fc40ec` с точными путями таблицы опор, включая inspect_history и весь corpus/driver. Оба loss-файла побайтово на `f24c6718b608d4cecf4620048c09bb21d44f463a`; lib.rs целиком на `f4e66e2921fd8bfba4f0539037efc1ae2cc565ee`. Исторические E21/E22/E30 также побайтово на `63165e63ad96949960f25f372ec85eae3f76423f`; принятый исторический diff 13 A не объявлен пустым и не расширен. Все прочие tracked-файлы побайтово на исходном E08 HEAD `15f02cbdacca3f3ec2abaddcd3b1127e993fd522`, untracked отсутствуют. Все 49 строк матрицы побайтово прежние, включая E49.

E07 с его комментарием: SHA256 `17483bb4cfb1c2bb2f290affba303e4be13aab0f9187b42869f6fad47fd2225d`; `block_snapshots` с комментарием: SHA256 `a56822e957e57c84a5c1bf6fc4cf2980be093410bd623b42b9d8fa9b8263600b`. Оба диапазона побайтово сверены с 15f02cbd. Точный итоговый allowlist diff: только задание и r9b-файл; никаких новых файлов/подключений/dependencies или production.

Локальные доказательства: `/tmp/e08-before.log`, `/tmp/e08-after.log`, `/tmp/e08-fmt-initial.log`, `/tmp/e08-fmt.log`, `/tmp/e08-clippy.log`, `/tmp/e08-protection.log`, `/tmp/e08-check-protection.py`. Нужные поимённые исходы, команды и выводы сохранены здесь; временные логи не заменяют отчёт. Независимое Astra max новой E08-опоры, CI, полный workspace, другие runtime-группы, H/P, E46, recovery/Android и настоящие power-loss/process-kill не выполнены этим этапом. E49/M110 остаются неснятыми блокерами; ожидаемый RED не разрешает production/merge/release.

### Узкий этап E21–E36, 2026-12-28 — выполнена новая защита

- Новая тестовая опора: `f24c6718b608d4cecf4620048c09bb21d44f463a`; первый коммит узкого этапа включает ровно задание и два тестовых файла. Этот последующий docs-коммит лишь фиксирует полный SHA и уточняет отчёт; diff двух защищённых файлов от новой опоры пуст. Коммиты f24c6718 и последующий 15f02cbd опубликованы в `origin/work/journal-ffi-expectations` до начала E08.
- Фактически `gpt-6.1-sol`, `xhigh`; назначение и три файла закреплены до изменения тестов. Подагентов нет; production, остальные 33 сценария, зависимости и подключения не менялись. Изначально отчёт передавал локальные коммиты; до E08 они опубликованы координатором, как уточнено выше. Новая защита не является готовой реализацией, CI этим отчётом не заявлен.
- Прочитаны AGENTS/README/AGENT_ROLES/TEMPLATE и CODEX:35–55 основного клона, замечания и допуск Astra max. В основном клоне `graphify-out/graph.json` существует, датирован 7 ноября и отстаёт; координатор ранее выполнил graphify query. Здесь основной query также вызван перед чтением исходников и повторён адресно перед фиксацией отчёта; актуальные границы сверены с Git/кодом и допуском Astra, граф не обновлялся.
- Добавлены отдельные `InputInventory` и `verify_refusal_twice`: исходная опись единожды после fault/rewind и закрытия writer; ровно две попытки Core::open; точный `CoreError::Unavailable` и русский текст из oracle A; ошибочный Ok закрывается до описи. Нарушения обеих попыток собираются до общего assert. Ошибка чтения после попытки тоже собирается и не пропускает вторую. Исключён только корневой обычный lock; все относительные пути, типы, bytes, пустые каталоги, symlink-цели, saved/tmp/aside/sidecar/blocker входят в сравнение. Ссылки не разыменовываются, включая ссылку вместо корня: для пустого relative используется сам root без завершающего разделителя. После fault нет новых Database/Journal open, catch_up/repair или запросов SQL; `closed_database` лишь читает bytes/проверяет закрытые WAL/SHM.
- `retained`, E21/E22/E30, Snapshot, Fixture-поля, populated/empty/fault/rewind_database/verify_twice и оставшиеся прежние helpers побайтово идентичны исходной опоре. Только 13 имён/исходов заменены согласованными A; параметры Compact/Fault/deletions и rewind прежние. Удалены ставший мёртвым `restored_report` и импорт по уточнению координатора; предупреждения не подавлялись.
- Замечания вне исполнения: E08 требует реального compaction/poison-repair пути (например, panic_inside_the_lock), точного Storage-контекста и первых четырёх like после отказа/снятия blocker/reopen; E46 требует отдельного runtime Damaged на открытой SQL и остановки при невоспроизводимости; E06/carried=0 — отдельный пустой H, ненулевые восемь доменов — отдельный H до lower-операции; E11 сохраняет обе старые mirror-копии. E49 остаётся неснятым recovery-блокером.

#### Поимённый свежий runtime до/после

Все строки относятся к `core/ffi/src/journal_loss_tests.rs`; это реально выполненные тесты, не вывод из матрицы. До — чистые тестовые исходники `7622e57754eedb0b40509c58fc2a05acb148fa1e` (= исторические `63165e63ad96949960f25f372ec85eae3f76423f`); после — новые тесты на том же неизменном production. Новые 13 A ожидаемо RED: каждая из двух попыток вернула ошибочный Ok, после закрытия Core inventory отличается от единственного исходного снимка; никакой RED не заменён ошибкой компиляции. Три O GREEN и побайтово прежние.

| ID | Прежнее имя | До | Новое имя | После | Фактические обе попытки |
|---|---|---|---|---|---|
| E21 | `intact_compacted_journal_keeps_exact_data_twice` | GREEN | `intact_compacted_journal_keeps_exact_data_twice` | GREEN | ordinary / ordinary; exact Snapshot |
| E22 | `intact_snapshot_and_newer_tail_keep_exact_data_twice` | GREEN | `intact_snapshot_and_newer_tail_keep_exact_data_twice` | GREEN | ordinary / ordinary; exact Snapshot |
| E23 | `damaged_snapshot_recovers_sqlite_data_and_preserves_input_twice` | GREEN | `damaged_snapshot_refuses_and_preserves_latest_sql_inputs_twice` | RED | Ok / Ok; inventory false / false |
| E24 | `missing_journal_directory_keeps_intact_sqlite_data_twice` | RED | `missing_journal_directory_refuses_and_preserves_latest_sql_inputs_twice` | RED | Ok / Ok; inventory false / false |
| E25 | `empty_replacement_journal_keeps_intact_sqlite_data_twice` | RED | `empty_replacement_journal_refuses_and_stays_empty_twice` | RED | Ok / Ok; inventory false / false |
| E26 | `missing_compacted_snapshot_keeps_intact_sqlite_data_twice` | RED | `missing_compacted_snapshot_refuses_and_preserves_all_inputs_twice` | RED | Ok / Ok; inventory false / false |
| E27 | `missing_only_tail_keeps_intact_sqlite_data_twice` | RED | `missing_only_tail_refuses_without_creating_a_snapshot_or_tail_twice` | RED | Ok / Ok; inventory false / false |
| E28 | `missing_snapshot_with_newer_tail_keeps_intact_sqlite_data_twice` | RED | `missing_snapshot_with_newer_tail_refuses_and_preserves_all_inputs_twice` | RED | Ok / Ok; inventory false / false |
| E29 | `missing_newer_tail_above_old_snapshot_keeps_latest_data_twice` | RED | `missing_newer_tail_above_old_snapshot_refuses_and_preserves_latest_sql_twice` | RED | Ok / Ok; inventory false / false |
| E30 | `new_empty_installation_stays_empty_without_recovery_twice` | GREEN | `new_empty_installation_stays_empty_without_recovery_twice` | GREEN | ordinary / ordinary; exact Snapshot |
| E31 | `lagging_sqlite_recovers_new_operations_from_snapshot_and_tail_twice` | GREEN | `lagging_sqlite_with_new_operations_refuses_and_preserves_both_versions_twice` | RED | Ok / Ok; inventory false / false |
| E32 | `lagging_sqlite_does_not_resurrect_deletions_from_newer_tail_twice` | GREEN | `lagging_sqlite_with_deletions_in_newer_tail_refuses_and_preserves_inputs_twice` | RED | Ok / Ok; inventory false / false |
| E33 | `lagging_sqlite_does_not_resurrect_deletions_from_newer_snapshot_twice` | GREEN | `lagging_sqlite_with_deletions_in_newer_snapshot_refuses_and_preserves_inputs_twice` | RED | Ok / Ok; inventory false / false |
| E34 | `missing_tail_does_not_resurrect_unlike_removed_entry_or_deleted_playlist_twice` | RED | `missing_tail_after_deletions_refuses_and_preserves_latest_sql_twice` | RED | Ok / Ok; inventory false / false |
| E35 | `missing_journal_keeps_deletions_and_new_operations_in_sqlite_twice` | RED | `missing_journal_after_deletions_refuses_and_preserves_latest_sql_twice` | RED | Ok / Ok; inventory false / false |
| E36 | `damaged_snapshot_does_not_resurrect_sqlite_deletions_twice` | GREEN | `damaged_snapshot_after_deletions_refuses_and_preserves_latest_sql_twice` | RED | Ok / Ok; inventory false / false |

До: **8 GREEN / 8 RED / 0 ignored**, exit 101; после: **3 GREEN / 13 RED / 0 ignored**, exit 101, 232 filtered. Все 26 A-попыток реально выполнены; их нарушения сохранности показаны в stderr после закрытия ошибочного Core, сравнение каждый раз с исходной описью, не с изменённой первой попыткой. Компиляция обеих версий успешна. Первая версия новой защиты уже имела ровно этот исход; после замечания координатора о root.join("") повторён весь адресный набор и обе статические проверки. Это единственная содержательная коррекция до фиксации опоры; ожидаемые RED production-правками не исправлялись. Начальный fmt обнаружил только лишнюю пустую строку после удаления restored_report; локальный rustfmt двух назначенных файлов устранил её до проверок.

#### Команды и прочая проверка

Первый baseline фактически запущен из корня назначенного worktree с `--manifest-path core/Cargo.toml` (Cargo запускает lib-tests из каталога crate); последующие проверки — из `core/` на Rust 1.98.1. `CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0` использованы для всех Cargo test/clippy. Полный workspace не запускался по узкому назначению; после будущей реализации полные workspace/CI обязательны.

```bash
# baseline, cwd=/home/puflik/src/Plinth-journal-ffi-expectations
CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 cargo +1.98.1 test --manifest-path core/Cargo.toml -p plinth-ffi --lib --locked journal_loss_tests:: -- --nocapture
# финальные, cwd=/home/puflik/src/Plinth-journal-ffi-expectations/core
CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 cargo +1.98.1 test -p plinth-ffi --lib --locked journal_loss_tests:: -- --test-threads=1
cargo +1.98.1 fmt --all -- --check
CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 cargo +1.98.1 clippy -p plinth-ffi --all-targets --locked -- -D warnings
# cwd=/home/puflik/src/Plinth-journal-ffi-expectations
git diff --check
```

Fmt и строгий scoped clippy: exit 0. Все неизменные группы из таблицы опор проверены `git diff <полный SHA> -- <перечень группы>`: b91a1a80d6fe37ff834dd1aec26318769dfd0c6c, c250c368e8e6be75544724b3e69e335b44756aa4, 9971b103b6d0e15be826ec1bb10e4ed36ccc9487 (включая inspect_history_tests), ea7638f5498d93cf0e8aafa2a1809a0d59fc40ec — diff пуст. `core/ffi/src/lib.rs` побайтово на f4e66e2921fd8bfba4f0539037efc1ae2cc565ee; cfg(test)-подключения startup_probe/startup_probe_wal/inspect/inspect_history побайтово на 9971b103b6d0e15be826ec1bb10e4ed36ccc9487. Остальные 33 сценария/их целые source-файлы побайтово прежние относительно 7622e57754eedb0b40509c58fc2a05acb148fa1e. Diff от этой основы содержит ровно три разрешённых файла. Исторический 63165e6 документирован как сознательно изменённый в 13 именованных исходах, не объявлен чистым diff и не заменён новой опорой.

Дополнительно извлечённый фактический InputInventory проверен отдельным одноразовым Rust-harness в /tmp: обычный root lock исключается, nested lock сохраняется, пустые каталоги и saved/tmp/WAL входят; lock-каталог/ссылка учитываются; broken/loop symlink не разыменовываются; Unix socket тип учитывается; missing/changed/extra дают три точных нарушения; отсутствующий корень возвращает read error; заменившая корень symlink даёт ровно одну ссылочную запись без обхода цели. PASS. Первый sandbox-запуск не разрешил создание Unix socket; тот же harness без правок логики успешно выполнен с require_escalated. Это проверка helper, не дополнительные E-сценарии, crash-тест или product oracle.

Временные локальные доказательства: `/tmp/journal-ffi-expectations-before.log`, `-after.log`, `-results.json`, `-fmt.log`, `-clippy.log`, `-protection.log` с общим префиксом `/tmp/journal-ffi-expectations`; `/tmp/journal-ffi-inventory-check.rs` и `-check.log`. Поимённые результаты и заключения выше сохранены в Git-документе; временные логи не заменяют их.

Непроверено: полные workspace/CI, остальные 33 runtime повторно, H/P, E08/E46, recovery API/Android, реальные process-kill/power-loss, выбор источника/возобновление после обрыва. Требуется независимое Astra max новой опоры до любого production; E49 и M110 продолжают блокировать полный допуск.

### Предыдущий docs-only этап

- Фактически `gpt-6.1-sol`, `xhigh`; только планирование, без подагентов, реализации и новых/изменённых тестов.
- Записана матрица всех 49 прежних имён с входами, утверждениями, точными test-only преемниками и сохранёнными предметными проверками; проверены Git-основа и пять исторических групп защиты.
- Свежий runtime baseline на существующем артефакте того же чистого HEAD: 41 GREEN/8 RED, без ignored; новая компиляция/full workspace не заявлены.
- Проверка документа: 49/49 старых имён, 77 уникальных будущих обозначений, точные пути/области, все группы защиты без diff; `git diff --check` чистый. Локальный docs-коммит содержит только этот файл; его полный SHA сообщает координатору Git-результат, самоссылочный SHA в содержимое не вносится. Push оставлен координатору согласно назначению.
- Непроверено: выполнение новых ненаписанных oracle, пригодность H/P на подключённом барьере, recovery API/Android и настоящие crash-протоколы; E49 явно блокирует полный допуск.

### Постоянная пара E44, 2026-12-28 — назначение до тестов

- **Назначенная и фактическая модель:** `gpt-6.1-sol`, `xhigh`; окна координатора 58%/40%, разрешение Sol действует; подагентов нет. Роль — планировщик защищённых тестов, не исполнитель production.
- **Основа:** чистая `work/journal-ffi-expectations` на `5092f5359732221bf03bc599cbfc171d05d61fd3`, worktree `/home/puflik/src/Plinth-journal-ffi-expectations`. Назначение — `journal-e46-pair-review-20261228.md:27–36` основного клона, принятое Astra max. До production обязательно новое независимое Astra max ревью пары и её опоры.
- **Цель/решение:** по неизменной E44 заменить только старый `a_failed_migration_does_not_lock_the_person_out` двумя самостоятельными A/O. Исходная реальная схема уже последняя; старая проверка подменяет только заявленный user_version, а не проверяет настоящую миграцию старой схемы.
- **Файлы:** менять ровно `core/ffi/src/r1_5_tests.rs` (локальные test-only helpers/комментарии допустимы) и этот документ. Production/API/подключения/зависимости и любые другие файлы не менять. Соседи, library migrations 1–4, lower recovery/corpus и E49/M110 неизменны. Остальные широкие или прежние узкие назначения выше этим этапом не активируются.
- **Контекст:** прочитаны AGENTS/README/AGENT_ROLES/TEMPLATE, ограниченный актуальный CODEX, все критерии E44 и исходник. Применён `rust-testing`; production-фаза TDD здесь запрещена. Query уже выполнен координатором; граф отстаёт, актуальность сверена с Git и исходниками. Старый исходник и все 65 строк до правок сохранены в `/tmp/plinth-e44-pair-lkqvjfc4/`; 49 строк извлечены только между индивидуальной матрицей и `### journal_loss:`, 16 строк — отдельно из прежнего loss-отчёта.
- **Baseline до замены:** HEAD/ветка и чистота подтверждены; точный старый исходник сохранён как `/tmp/plinth-e44-pair-lkqvjfc4/before-r1_5_tests.rs`. До правки теста адресно выполнен `r1_5_tests::a_failed_migration_does_not_lock_the_person_out`: exit 0, 1 passed/0 failed/0 ignored/249 filtered, 0.221s вместе с Cargo; точные argv/env/exit — `/tmp/plinth-e44-pair-lkqvjfc4/baseline.json`, исходный вывод — `/tmp/plinth-e44-pair-lkqvjfc4/baseline.log`. Старый GREEN реально подтверждён, не выведен из матрицы.
- **A/инварианты:** собственные Scratch/TrackId; штатный Core создаёт подтверждённый like и закрывается, WAL отсутствует, исходный header не равен 1. Изменить ровно `[60,64)` SQL на `1_u32.to_be_bytes()`, доказать прежнюю длину и неизменность всех прочих bytes. После fault не открывать хранилища до двух назначенных Core::open; одна рекурсивная исходная опись включает пути/типы/bytes/пустые каталоги/symlink-цели, без следования ссылкам; исключён лишь обычный корневой lock, ошибка чтения — нарушение. Обе попытки без восстановления требуют именно `CoreError::Unavailable` с текстом `Невозможно определить актуальные данные библиотеки. Доступные исходные файлы сохранены.` Каждая сравнивается с одной исходной описью; SQL/header/device/journal/marker/aside/pending/tmp включены. Ошибочный Ok закрыть до capture, накопить нарушения и обязательно исполнить второй open до общего assert.
- **O:** отдельные Scratch/TrackId, корректная последняя схема без fault; подтвердить исходный like, обычный успешный reopen, like=true, три startup-флага false, отсутствие `.migration-failed-*`.
- **Проверки:** из `core/`, Rust 1.98.1, debug=0, собственный `core/target`, новый TMPDIR `/tmp/plinth-e44-pair-lkqvjfc4/tmp`. Старый baseline и два новых полных имени — отдельно `cargo +1.98.1 test --locked --offline -p plinth-ffi --lib <имя> -- --exact --test-threads=1 --nocapture`. Новый O должен быть GREEN, A — содержательный runtime RED после обеих попыток; compile/setup failure не засчитывается. Затем только `rustfmt +1.98.1 --config-path ./rustfmt.toml ffi/src/r1_5_tests.rs`, `cargo +1.98.1 fmt -p plinth-ffi -- --check`, `cargo +1.98.1 clippy --locked --offline -p plinth-ffi --all-targets -- -D warnings`, diff/protection/65 byte-row checks. Exact argv/exit/logs будут сохранены. Workspace/Android не назначены.
- **Готово/остановка:** только разрешённый diff, содержательные baseline/O/A, все прежние опоры и 65 оригиналов сохранены; неожиданная ошибка допускает одну коррекцию в allowlist, повторная — стоп/отчёт. Противоречие fault/oracle сразу вернуть Astra без подмены. Первый локальный коммит — тест+задание; второй docs-only закрепит полный E44 SHA, защищающий весь файл, без самоссылки и замены прежних опор. `git commit --only -F <файл>`, без AI-подписи; без push/main/merge/release.

#### Промежуточные факты E44

Старый E44 GREEN: 1 passed/249 filtered/0 ignored, exit 0, test runtime 0.07s. Новая самостоятельная O GREEN: `r1_5_tests::healthy_compatible_schema_keeps_the_confirmed_like`, exit 0, 1 passed/250 filtered/0 ignored, test runtime 0.04s; confirmed_like=true, корректный user_version=4, reopen даёт like=true и `(false,false,false)`, quarantine отсутствует. A использует другой Scratch/TrackId; исходный like=true, WAL отсутствует, user_version=4; ровно `[60,64)` заменены на 1 при прежних 249856 SQL bytes, префикс/суффикс проверены целиком. Между fault и назначенными A нет открытий хранилищ.

A — содержательный runtime RED, exit 101, 0 passed/1 failed/250 filtered/0 ignored, test runtime 0.07s: обе последовательные попытки реально вернули `Ok(Core), closed, inventory_exact=false`. Уже первая изменила SQL/header обратно на 4 и создала `library.db.bak-1798484013791-v1` и `library.db.migration-failed-1798484013792`, оба 249856 bytes; обе описи показывают те же три нарушения относительно одного исходного снимка. Device (36 bytes), journal/snapshot (26 bytes), journal/tail (150 bytes) побайтово сохранены; новых WAL/SHM/marker/pending/tmp не наблюдалось. Итоговый assert выполнен только после второй попытки; это ожидаемый дефект существующего авторемонта, не compile/setup failure. Production не изменялся.

Локальная опись повторяет проверенный E46-подход, не меняя защищённый `r1_12_tests.rs`: BTreeMap относительных путей, типы/полные bytes/пустые каталоги/symlink-цели, symlink_metadata без следования ссылкам; единственное исключение — обычный корневой lock. Ошибка чтения после любой попытки накапливается и не пропускает вторую. Для диагностики SQL дополнительно печатается сырая версия `[60,64)` без SQL-open; само сравнение остаётся полным побайтовым. Нет ignore/allow/should_panic, допуска любого Err или ремонта входа тестом.

#### Команды и итог проверки E44

Все Cargo-процессы использовали cwd `/home/puflik/src/Plinth-journal-ffi-expectations/core`, `CARGO_PROFILE_DEV_DEBUG=0`, `CARGO_PROFILE_TEST_DEBUG=0`, `CARGO_TARGET_DIR=/home/puflik/src/Plinth-journal-ffi-expectations/core/target`, `TMPDIR=/tmp/plinth-e44-pair-lkqvjfc4/tmp`. Точные argv/env/exit/полное время каждого процесса сохранены в одноимённых JSON рядом с полными stdout/stderr логами:

```bash
cargo +1.98.1 test --locked --offline -p plinth-ffi --lib r1_5_tests::a_failed_migration_does_not_lock_the_person_out -- --exact --test-threads=1 --nocapture
cargo +1.98.1 test --locked --offline -p plinth-ffi --lib r1_5_tests::healthy_compatible_schema_keeps_the_confirmed_like -- --exact --test-threads=1 --nocapture
cargo +1.98.1 test --locked --offline -p plinth-ffi --lib r1_5_tests::inconsistent_schema_header_refuses_without_migration_or_quarantine_twice -- --exact --test-threads=1 --nocapture
rustfmt +1.98.1 --config-path ./rustfmt.toml ffi/src/r1_5_tests.rs
cargo +1.98.1 fmt -p plinth-ffi -- --check
cargo +1.98.1 clippy --locked --offline -p plinth-ffi --all-targets -- -D warnings
# cwd=/home/puflik/src/Plinth-journal-ffi-expectations
python3 /tmp/plinth-e44-pair-lkqvjfc4/protection.py
git diff --check 5092f5359732221bf03bc599cbfc171d05d61fd3
```

Логи `/tmp/plinth-e44-pair-lkqvjfc4/{baseline,healthy,refusal,rustfmt,fmt,clippy}.log` и одноимённые `.json`, воспроизводимая обёртка `run.py`; старый точный тест — `before-r1_5_tests.rs`, документ — `before-journal-ffi-expectations.md`. Rustfmt только разрешённого файла, FFI fmt и строгий scoped Clippy — exit 0; Clippy 1.924s вместе с Cargo. Неожиданных сбоев/коррекций не было; production не исправлялся ради ожидаемого RED.

`protection.py`/`protection.log`: 49 уникальных исходных строк только индивидуальной матрицы — побайтово прежние, SHA256 `b132b7397a831f93519de987740c8154085ea0a06d623c9c2b9156618d54eef1`; 16 отдельных строк старого loss-отчёта — побайтово прежние, SHA256 `6648225d1ef7720ef786bfb507ce62ab92aa206bb6296d9c4a1a44bdb49b8960`. Оригиналы — `original-matrix-49.rows` и `original-loss-16.rows`. Проверены целые защищённые файлы по полным опорам: b91a1a80d6fe37ff834dd1aec26318769dfd0c6c (2), c250c368e8e6be75544724b3e69e335b44756aa4 (2), 9971b103b6d0e15be826ec1bb10e4ed36ccc9487 (4, включая inspect_history), ea7638f5498d93cf0e8aafa2a1809a0d59fc40ec (54, включая весь corpus/изготовитель), f24c6718b608d4cecf4620048c09bb21d44f463a (2 loss), 7437714138ed6e57c2e07865bc9e42975494060c (E08), 1a17fe534adcab06e4b2c8bf996ba8fcbd2fb514 (E46), f4e66e2921fd8bfba4f0539037efc1ae2cc565ee (lib.rs). Все bytes совпали; историческая 63165e6 не подменяется. Весь diff от 5092f53 содержит ровно два разрешённых файла, поэтому все прочие источники и подключения также побайтово прежние. `git diff --check` exit 0.

Содержание первого коммита — только этот отчёт/назначение и новый `r1_5_tests.rs`; следующий отдельный docs-only закрепит полный E44 SHA, защищающий весь файл. Локальные коммиты выполняются без AI-подписи через `git commit --only -F <файл>`; push/merge/rebase/main/release не выполняются. Требуется независимое Astra max пары E44 и её полной опоры до production. Workspace/Android/CI, свежий runtime нормальных migrations 1–4 и нижних recovery/corpus, process-kill/power-loss не проверялись; их файлы сохранены. E49/M110 и полноценный recovery-допуск остаются открытыми.

#### Полная новая защитная опора E44

Первый локальный коммит `a9d09e08184bda13bef04e4adcd647166460fee8` содержит ровно `core/ffi/src/r1_5_tests.rs` и это задание. Этот последующий отдельный docs-only коммит закрепляет полный SHA без самоссылки и защищает весь тестовый файл; diff `git diff a9d09e08184bda13bef04e4adcd647166460fee8 -- core/ffi/src/r1_5_tests.rs` пуст. Опоры E46/E08/loss и четырёх прежних групп не заменены. Все 49+16 оригинальных строк по-прежнему побайтово идентичны; после добавления SHA повторены protection и diff --check. Фактически `gpt-6.1-sol`, `xhigh`; push не выполнялся. Независимое Astra max ревью пары и опоры до production остаётся обязательным.

### E41/E42, 2026-12-29 — узкое назначение до тестов

- **Назначенная и фактическая модель:** `gpt-6.1-sol`, `xhigh`; назначение координатора по Astra max `journal-e44-review-20261228.md:25–34`. Окна переданы координатором 86%/45%; постоянное разрешение Sol действует, подагентов нет. День автора — 29 декабря, Екатеринбург.
- **Основа:** `b3f3b403b6172bb91fac0973b107fd318f8e9d0c`; ветка/worktree прежние. Перед тестами HEAD и чужие изменения проверяются, исходники и обе старые GREEN сохраняются.
- **Цель/решение:** заменить только старые E41/E42 четырьмя точными самостоятельными A/H из неизменной матрицы. Сначала оба baseline, затем два H с явным `plinth_sync::journal::rebuild` на собственных независимых Scratch/TrackId и новых валидных SQL; до rebuild recovery=None, like=false, mark=None, после like=true и mark=journal.mark(); после закрытия lower writers два обычных Core open с like=true и тремя false. Bytes здорового источника/device/journal сохранить. Противоречие H немедленно возвращается Astra до замены старых тестов.
- **Инварианты/файлы:** менять только этот документ и существующий `#[cfg(test)] mod tests` в `core/ffi/src/session.rs`. Production-префикс, E37–E40/E43, private writer/renewal, все прочие источники/подключения/dependencies, прежние опоры и 49+16 строк сохраняются побайтово. Новые helpers только внутри test-модуля; защищённый E44 читается как образец без правки.
- **Тесты:** A41 после подтверждённого like и закрытия Core удаляет ровно db/WAL/SHM (кроме NotFound любая ошибка проваливает setup). A42 без WAL меняет только первые 4096 SQL bytes на DE при прежней длине/суффиксе. После fault никаких lower open/rebuild. Одна полная рекурсивная опись после fault; две Core::open, точный Unavailable/текст, после каждой сравнение с той же описью; исключён только обычный корневой lock. Ошибочный Ok закрыть, ошибки накапливать, общий assert после второй попытки.
- **Проверки:** Rust 1.98.1, debug=0, собственные core/target и TMPDIR; каждое полное baseline/H/A имя отдельно `cargo +1.98.1 test --locked --offline -p plinth-ffi --lib <имя> -- --exact --test-threads=1 --nocapture`. Потом `session::tests::`, проектный fmt с config из core, scoped fmt/clippy и diff --check; exact argv/env/exit и результаты немедленно в логах/отчёте.
- **Готово/стоп:** оба baseline/H GREEN; обе A runtime RED после двух попыток, только они RED среди session-соседей. При неожиданном провале одна коррекция, повторный — стоп. При противоречии H/fault/oracle — стоп со старыми тестами. Production/Android/workspace/публикации не разрешены. При успехе два локальных `git commit --only -F` без AI-подписи: тест+задача, затем docs-only с полным новым SHA; push не назначен. До production обязательно новое независимое Astra max H/A и границы защиты.
- **Контекст:** обязательные AGENTS/README/AGENT_ROLES/TEMPLATE и ограниченный CODEX прочитаны; graphify query уже выполнил координатор, граф отстаёт. Чужие изменения основного клона не принадлежат этапу.
- **Логи:** `/tmp/plinth-e41-e42-015quiub`; статус: назначение записано до backup/тестов, начинается сохранение исходников и baseline.


- E41/E42 runtime `session::tests::a_deleted_database_comes_back_from_the_journal`: exit 0, 0.206s; exact argv/env/output — `/tmp/plinth-e41-e42-015quiub/a_deleted_database_comes_back_from_the_journal.json`/`/tmp/plinth-e41-e42-015quiub/a_deleted_database_comes_back_from_the_journal.log`.

- E41/E42 runtime `session::tests::a_corrupted_database_is_recovered_without_loss`: exit 0, 0.184s; exact argv/env/output — `/tmp/plinth-e41-e42-015quiub/a_corrupted_database_is_recovered_without_loss.json`/`/tmp/plinth-e41-e42-015quiub/a_corrupted_database_is_recovered_without_loss.log`.

- E41/E42 baseline: оба старых теста реально GREEN (exit 0; 1 passed/250 filtered каждый), исходный session.rs сохранён. До замены старых добавлены только два самостоятельных H/helpers; начинается проверка явного rebuild на независимых копиях. Старые E41/E42 пока сохранены.

- E41/E42 runtime `session::tests::explicit_rebuild_on_a_separate_healthy_fixture_keeps_the_confirmed_like`: exit 101, 3.652s; exact argv/env/output — `/tmp/plinth-e41-e42-015quiub/explicit_rebuild_on_a_separate_healthy_fixture_keeps_the_confirmed_like.json`/`/tmp/plinth-e41-e42-015quiub/explicit_rebuild_on_a_separate_healthy_fixture_keeps_the_confirmed_like.log`.

- Единственная коррекция E41/E42: первый H скомпилирован, setup упал NotFound при копировании device: Scratch задаёт путь, но не создаёт каталог. Исходный лог/argv сохранены в `h-first-setup-failure.log/json`. Добавлен только `fs::create_dir` самостоятельной копии до fs::copy; fault/rebuild/oracle неизменны, старые тесты ещё не заменены. Это не runtime RED; повторный неожиданный провал означает стоп.

- E41/E42 runtime `session::tests::explicit_rebuild_on_a_separate_healthy_fixture_keeps_the_confirmed_like`: exit 0, 1.623s; exact argv/env/output — `/tmp/plinth-e41-e42-015quiub/explicit_rebuild_on_a_separate_healthy_fixture_keeps_the_confirmed_like.json`/`/tmp/plinth-e41-e42-015quiub/explicit_rebuild_on_a_separate_healthy_fixture_keeps_the_confirmed_like.log`.

- E41/E42 runtime `session::tests::explicit_rebuild_on_a_separate_clean_database_keeps_the_confirmed_like`: exit 0, 0.184s; exact argv/env/output — `/tmp/plinth-e41-e42-015quiub/explicit_rebuild_on_a_separate_clean_database_keeps_the_confirmed_like.json`/`/tmp/plinth-e41-e42-015quiub/explicit_rebuild_on_a_separate_clean_database_keeps_the_confirmed_like.log`.

- Оба H до замены старых GREEN: recovery=None/like=false/mark=None доказаны до явного rebuild; после like=true и mark=journal.mark(); lower handles закрыты, оба обычных open дают like=true и три false. Исходная здоровая опись и скопированные device/journal побайтово сохранены. Полный промежуточный исходник со старыми тестами — `h-green-with-old-tests-session.rs`; только теперь старые E41/E42 заменены двумя A.

- E41/E42 runtime `session::tests::deleted_sql_with_remaining_device_and_journal_refuses_twice`: exit 101, 3.286s; exact argv/env/output — `/tmp/plinth-e41-e42-015quiub/deleted_sql_with_remaining_device_and_journal_refuses_twice.json`/`/tmp/plinth-e41-e42-015quiub/deleted_sql_with_remaining_device_and_journal_refuses_twice.log`.

- E41/E42 runtime `session::tests::corrupted_sql_header_refuses_without_quarantine_or_rebuild_twice`: exit 101, 0.248s; exact argv/env/output — `/tmp/plinth-e41-e42-015quiub/corrupted_sql_header_refuses_without_quarantine_or_rebuild_twice.json`/`/tmp/plinth-e41-e42-015quiub/corrupted_sql_header_refuses_without_quarantine_or_rebuild_twice.log`.

- A41/A42 — runtime RED (exit 101), setup и компиляция успешны, у каждой две реально выполненные попытки `Ok(Core), closed, inventory_exact=false`; итоговый assert после второй. A41 создала `library.db` 249856 bytes. A42 заменила 249856 SQL bytes и создала `library.db.corrupt-1798484748418` 249856 bytes. Device 36, snapshot 26, tail 150 bytes не изменились; отличия в логах сопоставлены с единственным исходным post-fault inventory. Никаких lower open/rebuild после fault нет.

- E41/E42 проверка `session-neighbors`: exit 101, 1.919s; exact argv/env/output — `/tmp/plinth-e41-e42-015quiub/session-neighbors.json`/`/tmp/plinth-e41-e42-015quiub/session-neighbors.log`.

- E41/E42 проверка `fmt`: exit 0, 0.185s; exact argv/env/output — `/tmp/plinth-e41-e42-015quiub/fmt.json`/`/tmp/plinth-e41-e42-015quiub/fmt.log`.

- E41/E42 проверка `clippy`: exit 0, 2.027s; exact argv/env/output — `/tmp/plinth-e41-e42-015quiub/clippy.json`/`/tmp/plinth-e41-e42-015quiub/clippy.log`.

- E41/E42 проверка `protection`: exit 0, 0.283s; exact argv/env/output — `/tmp/plinth-e41-e42-015quiub/protection.json`/`/tmp/plinth-e41-e42-015quiub/protection.log`.


#### Команды и итог проверки E41/E42

Фактически `gpt-6.1-sol`, `xhigh`. Все Cargo-запуски из `/home/puflik/src/Plinth-journal-ffi-expectations/core`; одинаковое окружение: `CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR=/home/puflik/src/Plinth-journal-ffi-expectations/core/target TMPDIR=/tmp/plinth-e41-e42-015quiub/tmp`. Все зависимости offline/locked. Полные argv/env/exit и wall time каждого запуска сохранены в одноимённых `.json`, полный stdout/stderr — `.log` каталога `/tmp/plinth-e41-e42-015quiub`; `run.py`/`checks.py` воспроизводят команды. Применён `rust-testing`; production-фаза TDD запрещена назначением. Единственная коррекция setup явно сохранена, ошибки runtime RED ей не подменены.

```text
cargo +1.98.1 test --locked --offline -p plinth-ffi --lib session::tests::<полное имя> -- --exact --test-threads=1 --nocapture
rustfmt +1.98.1 --config-path ./rustfmt.toml ffi/src/session.rs
cargo +1.98.1 test --locked --offline -p plinth-ffi --lib session::tests:: -- --test-threads=1 --nocapture
cargo +1.98.1 fmt -p plinth-ffi -- --check
cargo +1.98.1 clippy --locked --offline -p plinth-ffi --all-targets -- -D warnings
python3 /tmp/plinth-e41-e42-015quiub/protection.py
git diff --check b3f3b403b6172bb91fac0973b107fd318f8e9d0c
```

Два старых baseline — каждый 1 passed/0 failed/250 filtered, exit 0. Оба самостоятельных H после явного rebuild — каждый 1 passed/0 failed/252 filtered, exit 0; исходный like=true подтверждён API, новая валидная SQL до rebuild имеет recovery=None/like=false/mark=None, после like=true и точный mark журнала, после закрытия lower handles два обычных открытия с `(false,false,false)`. Исходная здоровая установка и скопированные device/journal сохранены байтами. Никаких артефактов A или автоматического catch_up вместо доказанного rebuild нет.

Две адресные A — каждая 0 passed/1 failed/252 filtered, exit 101; обе попытки ошибочно Ok, Core закрывается перед каждой описью. Fault A41 удаляет только SQL/WAL/SHM, A42 меняет строго `[0,4096)` на DE при прежних 249856 bytes и всём суффиксе. Для каждой A одна post-fault полная рекурсивная опись; после каждой попытки та же ожидаемая опись сравнивает пути/типы/bytes/пустые каталоги/symlink-цели, без следования ссылкам; исключён только обычный корневой lock. Ошибки outcome и capture накапливаются, финальный assert после второй попытки. Полный session-прогон — 7 passed/2 failed/244 filtered/0 ignored, exit 101; обе H и прежние E37–E40/E43 GREEN, упали только две новые A.

Scoped fmt/Clippy — exit 0. `protection.log` подтверждает все прежние полные опоры: b91a1a80d6fe37ff834dd1aec26318769dfd0c6c (2 файла), c250c368e8e6be75544724b3e69e335b44756aa4 (2), 9971b103b6d0e15be826ec1bb10e4ed36ccc9487 (4, inspect_history включён), ea7638f5498d93cf0e8aafa2a1809a0d59fc40ec (54), f24c6718b608d4cecf4620048c09bb21d44f463a (2), 7437714138ed6e57c2e07865bc9e42975494060c (E08), 1a17fe534adcab06e4b2c8bf996ba8fcbd2fb514 (E46), a9d09e08184bda13bef04e4adcd647166460fee8 (весь E44), f4e66e2921fd8bfba4f0539037efc1ae2cc565ee (lib.rs). Историческая 63165e6 не подменена. Production-префикс session.rs и исходные E37–E40/E43 побайтово прежние. Других private writer/renewal-тестов в исходном модуле нет; новые этим этапом не добавлялись.

49 индивидуальных строк матрицы имеют прежний SHA256 `b132b7397a831f93519de987740c8154085ea0a06d623c9c2b9156618d54eef1`; 16 строк прежнего loss-отчёта — `6648225d1ef7720ef786bfb507ce62ab92aa206bb6296d9c4a1a44bdb49b8960`. Обе группы сохранены побайтово и отдельно. Весь diff от b3f3b40 содержит ровно два разрешённых файла; все другие источники и подключения прежние. Статический helper описи локален, защищённый E44 не менялся.

Не проверялись workspace/Android/CI, runtime других групп, реальные process-kill/power-loss, выбор источника или recovery user-flow; E49/M110 остаются открытыми. Production не реализован. Первый локальный коммит содержит тест-модуль и этот отчёт; следующий docs-only закрепляет полный SHA только тестового модуля, не production-префикса. Новое независимое Astra max ревью H/A и границы защиты обязательно до реализации. Push/merge/rebase/main/release не выполняются.

#### Полная новая защитная опора E41/E42

Первый локальный коммит `16bde1f4c8a0520c0104b786b6aab47cd089cfb1` содержит ровно `core/ffi/src/session.rs` и задание. Этот последующий docs-only коммит фиксирует полный SHA без самоссылки: защищён только существующий `#[cfg(test)] mod tests` в session.rs, включая четыре A/H и локальные helpers; production-префикс не объявляется защищённым тестом. SHA256 bytes после границы `#[cfg(test)]\nmod tests {` — `b29989ded2ce07aea53124da37a66bab90ed51426bf6c58573747ae92082da6e`. Исполнитель production не меняет/не удаляет/не глушит весь этот тестовый модуль; `git diff 16bde1f4c8a0520c0104b786b6aab47cd089cfb1 -- core/ffi/src/session.rs` сейчас пуст. Прежние полные опоры E44/E46/E08/loss и четырёх групп не заменены. Перед вторым коммитом повторены все побайтовые проверки 49+16/опор/production-префикса/соседей и diff --check. Фактически `gpt-6.1-sol`, `xhigh`; push не выполнялся. Требуется независимое Astra max ревью новой пары H/A и границы защиты до любого production.

### E48, 2026-12-29 — узкое назначение до тестов

- **Ветка/worktree/основа:** `work/journal-ffi-expectations`, `/home/puflik/src/Plinth-journal-ffi-expectations`, `8b87e3b5dda67f72d0e66cea08f20f5e8507881f`; исходный worktree чистый. Источник принятого Astra max решения — `journal-e41-e42-review-20261229.md:25–35` основного клона. Проверенные координатором окна 23%/50%, постоянное согласие Sol действует. Планировщик фактически `gpt-6.1-sol`, `xhigh`, без замены модели и без подагентов. Использованы README/AGENT_ROLES/TEMPLATE, ограниченные CODEX и rust-testing/rust-patterns; граф отстаёт, scoped graphify выполнен координатором.
- **Цель/решение:** отдельная пара A/H только E48 доказывает требуемый отказ автоматического ремонта SQL и совместимость явных нижних `rebuild` затем `relink`. Это test-only этап для пользовательских данных; production-реализация требует нового независимого Astra max ревью плана, H/A и границы защиты.
- **Файлы/инварианты:** менять только этот документ и существующий `#[cfg(test)] mod tests` в `core/ffi/src/api/online_api.rs`. Production-префикс, E49/все прежние соседи и helpers, подключения, зависимости, 49+16 строки и прежние опоры (включая test-модуль session/16bde1f) сохраняются побайтово. Новые helpers локальны модулю. Используются только существующие recorded fixture MIXG031 и синтетические записи; реальной сети, аудиозаписей и запросов нет.
- **План/тесты:** сохранить исходник, адресно подтвердить прежний E48 GREEN; добавить самостоятельный H со старым E48 и подтвердить GREEN до его замены. H имеет независимые source/rebuilt Scratch, подтверждённые like(ids[1])/user_data/ровно In My Dreams, копирует только здоровые device/journal (каталог Scratch создать явно), сверяет исходную полную опись, паспорт ID/online sources. Новая SQL: recovery=None, like=false, mark=None, пустой online catalog. Явный rebuild даёт like=true/точный mark, отдельный relink возвращает положительное число и материализует нужный паспорт/sources/единственный liked ID/название; повтор relink=0 без дублей/изменения catalog/mark. После закрытия lower writers два обычных Core open без online/scan дают тот же ID/название и три false; точная опись скопированных device/journal и здорового источника неизменна. Сохранить GREEN-H исходник со старым E48.
- **A/инварианты:** только после GREEN H заменить ровно старый E48 на `damaged_sql_with_a_liked_online_track_refuses_twice`. Своя confirmed установка, закрытый Core/нет WAL; изменить строго [0,4096)=DE, сохранив длину/весь суффикс/device/journal. После fault никаких lower open/rebuild/relink. Одна рекурсивная post-fault опись (пути/типы/bytes/пустые каталоги/symlink-цели, без следования ссылкам), исключён лишь обычный корневой lock. Две попытки Core::open требуют точный Unavailable и `Невозможно определить актуальные данные библиотеки. Доступные исходные файлы сохранены.`; каждая сравнивается с одной описью, ошибочный Ok закрыть, нарушения накопить до второй попытки.
- **Проверки:** cwd=core, Rust 1.98.1, debug=0, свой core/target и `/tmp/plinth-e48-sol-_mqauv4h/tmp`. Baseline/H/A — каждый отдельным полным именем `cargo +1.98.1 test --locked --offline -p plinth-ffi --lib <name> -- --exact --test-threads=1 --nocapture`; затем только `api::online_api::tests::` одним прогоном. Baseline/H GREEN, A содержательный runtime RED после двух попыток, все остальные онлайн-соседи включая E49 GREEN. Проектный rustfmt ограничить модулем, затем cargo fmt -p plinth-ffi -- --check, cargo clippy --locked --offline -p plinth-ffi --all-targets -- -D warnings, git diff --check; побайтовая защита всех прежних опор и 49+16. Не включать весь online_api.rs в старые опоры, защищающие лишь его подключение. Exact argv/env/exit и runtime-данные — в `/tmp/plinth-e48-sol-_mqauv4h`, исходный снимок `before-online_api.rs`.
- **Готово/остановка:** разрешённый diff, содержательные baseline/H/A/соседи, неизменные защиты; одна коррекция неожиданного сбоя, повторный — стоп. Противоречие H/fault/oracle сразу вернуть Astra со старым тестом, ожидания не ослаблять. При успехе два локальных `git commit --only -F <файл>` без AI-подписи: тест+задание, затем docs-only SHA защиты только test-модуля online_api.rs; прежние опоры не заменять. Push/main/merge/rebase/release, E49/M110 и иные этапы не разрешены.

#### Отчёт E48 по ходу

Назначение записано до правок тестов. Исходные bytes и 49+16 оригиналов сохранены в `/tmp/plinth-e48-sol-_mqauv4h`. Независимое Astra max до production обязательно; данное назначение production не реализует.

- E48 runtime `api::online_api::tests::a_liked_online_track_is_back_right_after_a_damaged_database`: exit 0, 0.255s; exact argv/env/output — `/tmp/plinth-e48-sol-_mqauv4h/a_liked_online_track_is_back_right_after_a_damaged_database.json`/`/tmp/plinth-e48-sol-_mqauv4h/a_liked_online_track_is_back_right_after_a_damaged_database.log`.

- E48 runtime `api::online_api::tests::explicitly_rebuilt_online_fixture_lists_the_liked_track_without_scanning`: exit 0, 3.179s; exact argv/env/output — `/tmp/plinth-e48-sol-_mqauv4h/explicitly_rebuilt_online_fixture_lists_the_liked_track_without_scanning.json`/`/tmp/plinth-e48-sol-_mqauv4h/explicitly_rebuilt_online_fixture_lists_the_liked_track_without_scanning.log`.

- E48 runtime `api::online_api::tests::explicitly_rebuilt_online_fixture_lists_the_liked_track_without_scanning`: exit 0, 1.551s; exact argv/env/output — `/tmp/plinth-e48-sol-_mqauv4h/explicitly_rebuilt_online_fixture_lists_the_liked_track_without_scanning.json`/`/tmp/plinth-e48-sol-_mqauv4h/explicitly_rebuilt_online_fixture_lists_the_liked_track_without_scanning.log`.

H GREEN получен до замены E48, затем повторён после проектного форматирования: новый чистый SQL имел recovery=None/like=false/mark=None/пустой catalog; rebuild дал like=true/точный mark при пустом catalog; relink восстановил ровно один трек, его materialized passport и два online sources. Повторный relink=0, catalog/sources/liked rows/mark прежние. Два обычных Core open без подключения online дали тот же ID, In My Dreams и (false,false,false). Точная опись скопированных device/journal и здорового source сохранена. GREEN-H исходник со старым E48 сохранён как `h-green-with-old-e48-online_api.rs`; исходная baseline GREEN. Теперь заменён только прежний E48 на A; helpers/соседи/E49 остаются прежними. Неожиданных сбоев/коррекций пока нет.

- E48 runtime `api::online_api::tests::damaged_sql_with_a_liked_online_track_refuses_twice`: exit 101, 2.077s; exact argv/env/output — `/tmp/plinth-e48-sol-_mqauv4h/damaged_sql_with_a_liked_online_track_refuses_twice.json`/`/tmp/plinth-e48-sol-_mqauv4h/damaged_sql_with_a_liked_online_track_refuses_twice.log`.

Первый A — содержательный runtime RED: обе попытки ошибочно Ok(Core), SQL заменена и добавлена library.db.corrupt-*. Обе ошибки сохранности накоплены. Статическая сверка затем убрала лишний полный capture для отдельной проверки device/journal: единственная исходная post-fault опись теперь одновременно проверяет device/journal против healthy snapshot и служит общим oracle обеим попыткам; ожидания/fault не ослаблены. GREEN-H функции и прежние соседи не менялись. Первоначальные H/A логи сохранены отдельно; неожиданных сбоев не было.

- E48 runtime `api::online_api::tests::damaged_sql_with_a_liked_online_track_refuses_twice`: exit 101, 1.828s; exact argv/env/output — `/tmp/plinth-e48-sol-_mqauv4h/damaged_sql_with_a_liked_online_track_refuses_twice.json`/`/tmp/plinth-e48-sol-_mqauv4h/damaged_sql_with_a_liked_online_track_refuses_twice.log`.

- E48 online-neighbors: exit 101, 0.638s; exact argv/env/output — `/tmp/plinth-e48-sol-_mqauv4h/online-neighbors.json`/`/tmp/plinth-e48-sol-_mqauv4h/online-neighbors.log`.

- E48 fmt: exit 0, 0.182s; exact argv/env/output — `/tmp/plinth-e48-sol-_mqauv4h/fmt.json`/`/tmp/plinth-e48-sol-_mqauv4h/fmt.log`.

- E48 clippy: exit 0, 2.204s; exact argv/env/output — `/tmp/plinth-e48-sol-_mqauv4h/clippy.json`/`/tmp/plinth-e48-sol-_mqauv4h/clippy.log`.

#### Команды и итог проверки E48

Фактически `gpt-6.1-sol`, `xhigh`, без подагентов. Исходная baseline: 1 PASS/0 FAIL/0 ignored (runtime 0.07s); H до замены E48: 1 PASS/0 FAIL/0 ignored (runtime 0.07s), после форматирования также GREEN (runtime 0.07s). Финальная A: 0 PASS/1 runtime FAIL/0 ignored (runtime 0.07s), exit 101; обе попытки ошибочно дали Ok(Core), изменили SQL и сохранили новый `library.db.corrupt-1798494824041`. Сравнение обеих попыток с единственной исходной post-fault описью — false. Это ожидаемый RED действующего авторемонта, не compile/setup failure. SQL до/после fault: 249856 bytes, строго первые 4096 равны DE, весь суффикс и device/journal сохранены до открытия; WAL отсутствует.

H после форматирования использовал track `01a2bea4-0e4d-7628-a9a5-740490c43723`; JournalMark { journal: -7451646116317449928, seq: 1 }. До rebuild SQL была новой: recovery=None, like=false, mark=None, catalog/online sources/liked rows пусты. После rebuild like=true/точный mark, catalog ещё пуст; отдельный relink вернул 1, материализовал точный паспорт и MP3/Vorbis sources MIXG031, единственная liked row — тот же ID и In My Dreams. Повторный relink=0, весь catalog/materialized sources/liked rows/mark побайтово либо по значениям прежние. Нижние writers закрыты до двух обычных Core open; оба дали тот же ID/название, like=true, три startup-флага false. Исходная здоровая полная опись и точная опись скопированных device/journal сохранились. H в окончательном онлайн-наборе также GREEN.

Онлайн-набор: **13 PASS / 1 runtime FAIL / 0 ignored**, exit 101, 240 filtered, runtime 0.53s. Единственная ошибка — новая A; E49 и все прежние соседи GREEN:

| Полное имя после `api::online_api::tests::` | Исход |
| --- | --- |
| `search_gives_a_section_per_provider` | GREEN |
| `switched_off_there_are_no_sections_and_no_streams` | GREEN |
| `no_network_is_a_problem_of_the_section_not_an_error` | GREEN |
| `album_tracks_carry_their_variants` | GREEN |
| `added_tracks_play_flac_on_wifi_and_mp3_on_cellular` | GREEN |
| `a_format_without_a_decoder_is_not_picked_while_there_is_another` | GREEN |
| `known_tracks_are_found_without_adding_the_rest` | GREEN |
| `added_tracks_are_liked_and_listed_like_local_ones` | GREEN |
| `a_liked_online_track_comes_back_with_a_journal_from_the_backup` | GREEN |
| `a_local_track_has_no_stream` | GREEN |
| `broken_tracks_from_kotlin_are_refused` | GREEN |
| `kotlin_gets_the_policy_headers_and_timeout` | GREEN |
| `explicitly_rebuilt_online_fixture_lists_the_liked_track_without_scanning` | GREEN |
| `damaged_sql_with_a_liked_online_track_refuses_twice` | RED (две попытки) |

Exact argv/cwd/env/exit/duration каждого адресного запуска и проверок сохранены в `/tmp/plinth-e48-sol-_mqauv4h/*.json`, вывод — в одноимённых `.log`. `h-initial-green.*` и `a-initial-red.*` сохраняют первые исходы, `before-online_api.rs` — исходник baseline, `h-green-with-old-e48-online_api.rs` — GREEN-H со старым E48. GREEN-H/prepare/copy-helper побайтово идентичны финалу. Скрипты `run.py`, `checks.py`, `add-h.py`, `add-a.py`, `protection.py` сохраняют порядок и конкретные операции. Неожиданных сбоев/попыток исправления не было; после первого ожидаемого A RED выполнено только документированное объединение post-fault capture без изменения oracle.

```text
# cwd=/home/puflik/src/Plinth-journal-ffi-expectations/core
# CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
# CARGO_TARGET_DIR=/home/puflik/src/Plinth-journal-ffi-expectations/core/target
# TMPDIR=/tmp/plinth-e48-sol-_mqauv4h/tmp
cargo +1.98.1 test --locked --offline -p plinth-ffi --lib api::online_api::tests::a_liked_online_track_is_back_right_after_a_damaged_database -- --exact --test-threads=1 --nocapture
cargo +1.98.1 test --locked --offline -p plinth-ffi --lib api::online_api::tests::explicitly_rebuilt_online_fixture_lists_the_liked_track_without_scanning -- --exact --test-threads=1 --nocapture
cargo +1.98.1 test --locked --offline -p plinth-ffi --lib api::online_api::tests::damaged_sql_with_a_liked_online_track_refuses_twice -- --exact --test-threads=1 --nocapture
cargo +1.98.1 test --locked --offline -p plinth-ffi --lib api::online_api::tests:: -- --test-threads=1 --nocapture
cargo +1.98.1 fmt -p plinth-ffi -- --check
cargo +1.98.1 clippy --locked --offline -p plinth-ffi --all-targets -- -D warnings
# cwd=/home/puflik/src/Plinth-journal-ffi-expectations
python3 /tmp/plinth-e48-sol-_mqauv4h/protection.py
git diff --check 8b87e3b5dda67f72d0e66cea08f20f5e8507881f
```

Scoped fmt/Clippy exit 0. Форматирование выполнялось через временный исходник по `core/rustfmt.toml`; production-префикс перед записью проверен побайтово. `protection.log` подтвердил 49 исходных матричных строк (SHA256 b132b7397a831f93519de987740c8154085ea0a06d623c9c2b9156618d54eef1) и 16 отдельных loss-строк (6648225d1ef7720ef786bfb507ce62ab92aa206bb6296d9c4a1a44bdb49b8960), прежние полные опоры b91a1a80d6fe37ff834dd1aec26318769dfd0c6c (2 файла), c250c368e8e6be75544724b3e69e335b44756aa4 (2), 9971b103b6d0e15be826ec1bb10e4ed36ccc9487 (4), ea7638f5498d93cf0e8aafa2a1809a0d59fc40ec (54), f24c6718b608d4cecf4620048c09bb21d44f463a (2), E08/7437714138ed6e57c2e07865bc9e42975494060c, E46/1a17fe534adcab06e4b2c8bf996ba8fcbd2fb514, E44/a9d09e08184bda13bef04e4adcd647166460fee8, lib.rs/f4e66e2921fd8bfba4f0539037efc1ae2cc565ee. Test-модуль session.rs побайтово на 16bde1f4c8a0520c0104b786b6aab47cd089cfb1, SHA256 b29989ded2ce07aea53124da37a66bab90ed51426bf6c58573747ae92082da6e. Историческая 63165e6 и прежние опоры не заменены. Все старые online-соседи/helpers/imports/E49, production-префикс и подключения сохранены; весь diff от основы содержит ровно два разрешённых файла. В проверку прежних опор не включён целиком online_api.rs вместо его подключения.

Первый локальный коммит включает только этот файл и test-модуль online_api.rs; последующий docs-only закрепит полный SHA защиты только существующего test-модуля, включая A/H и новые helpers. До production обязательно новое независимое Astra max H/A и границы защиты. Полные workspace/Android/CI, реальный process-kill/power-loss, реальная сеть, recovery API/UX и E49/M110 этим этапом не проверены и не разрешены; push/main/merge/rebase/release не выполняются. Граф отстаёт.

#### Полная новая защитная опора E48

Первый локальный коммит `51232b2aba623c8764317d7ffc46aacfb4c11e38` содержит ровно test-модуль `core/ffi/src/api/online_api.rs` и задание. Этот последующий отдельный docs-only коммит фиксирует полный SHA без самоссылки: **защищён только существующий `#[cfg(test)] mod tests` в online_api.rs**, включая E48 A/H, всех соседей и локальные helpers; production-префикс не объявляется защищённым тестом. SHA256 bytes после границы `#[cfg(test)]\nmod tests {` — `06a6de01a7cb66221743ef16e8fdc8eb8662c29b5efca8ed7e3a828d42e1cf42`. Исполнитель production не меняет/не удаляет/не глушит весь этот тестовый модуль. `git diff 51232b2aba623c8764317d7ffc46aacfb4c11e38 -- core/ffi/src/api/online_api.rs` пуст. Прежние полные опоры и session/16bde1f не заменены; историческая 63165e6 сохраняет прежний смысл.

Перед вторым коммитом повторены все побайтовые проверки 49+16/прежних опор/production-префикса/соседей/GREEN-H и diff --check; результаты — `/tmp/plinth-e48-sol-_mqauv4h/protection-after-sha.log`. Фактически `gpt-6.1-sol`, `xhigh`; push не выполнялся. Требуется независимое Astra max ревью H/A, сохранённого GREEN-H исходника со старым E48 и границы новой защиты до любого production. E49/M110 и полноценный recovery-допуск остаются открытыми.
### Уточнение навигации и текущего статуса, 2026-12-29

Назначенный и фактический планировщик `gpt-6.1-sol`, `xhigh`; окна координатора 38%/53%, разрешение Sol действует, подагентов нет. Основа docs-only правки — `7770980b09c5386d5825ba2b8b7f6d969b03ee73`. Уточнены текущая точка E48 и датировка старых назначений, E48 возвращён в «Отчёт исполнителя», итоговое «Ревью» перенесено вниз. Исторические результаты, команды, исходные опоры и все 49+16 строк сохранены. Проверки этого этапа — только scope, равенство строк и git diff --check; сборки не запускались. Первая строгая сверка обнаружила только дополнительный пустой разделитель перед новой записью; выполнена одна коррекция разделителя, повторная сверка PASS. Доказательства — `/tmp/plinth-e48-doc-navigation-c4vlelm7`. Это не новое назначение на тесты/production и не независимое ревью E48; push не выполняется.

## Ревью

### Текущий статус независимой приёмки на 2026-12-29

Принятые test-only этапы и файлы Astra max ревью в основном клоне/main:

- **E08:** Принят; [journal-e08-review-20261228.md](https://github.com/Puflik/Plinth/blob/394ea5059028836748bfa9431479b9ad5c9500b7/docs/work/journal-e08-review-20261228.md).
- **E21–E36:** Принят; [journal-loss-16-review-20261228.md](https://github.com/Puflik/Plinth/blob/394ea5059028836748bfa9431479b9ad5c9500b7/docs/work/journal-loss-16-review-20261228.md).
- **E44:** Принят; [journal-e44-review-20261228.md](https://github.com/Puflik/Plinth/blob/394ea5059028836748bfa9431479b9ad5c9500b7/docs/work/journal-e44-review-20261228.md).
- **E46:** Принят; [journal-e46-pair-review-20261228.md](https://github.com/Puflik/Plinth/blob/394ea5059028836748bfa9431479b9ad5c9500b7/docs/work/journal-e46-pair-review-20261228.md).
- **E41/E42:** Принят; [journal-e41-e42-review-20261229.md](https://github.com/Puflik/Plinth/blob/394ea5059028836748bfa9431479b9ad5c9500b7/docs/work/journal-e41-e42-review-20261229.md).
- **E48:** Ожидается независимое Astra max опоры `51232b2aba623c8764317d7ffc46aacfb4c11e38`, A/H и границы test-модуля online_api.rs; отчёт подготовки — `7770980b09c5386d5825ba2b8b7f6d969b03ee73`.

Принятие перечисленных тестов не разрешает production, не подтверждает готовность логики и не закрывает E49/M110. E49 не менять. Прежние защитные опоры остаются действующими, их результаты ниже и в отчёте не переписываются.

### Исторический статус после подготовки E08, 2026-12-28

Защита E21–E36 на f24c6718 принята независимым Astra max в `journal-loss-16-review-20261228.md`. Новая отдельная защита E08 выполнена по следующему изолированному допуску строк 56–71: требуется независимое `gpt-6-astra`, `max`, её фактического нового SHA и трёх runtime-результатов до любого production. Широкого test-only/production-допуска нет; остальные сценарии, recovery и полный цикл требуют отдельного назначения. E49 остаётся неснятым; релизы/merge main не разрешены.
