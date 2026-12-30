# journal-returned-capture — строгий read-only захват приватного PLNJ

> Файл задачи для исполнителя. Пишет планировщик; исполнитель меняет только
> раздел «Отчёт исполнителя». Порядок работы — `docs/work/README.md`.

- **Ветка:** `work/journal-returned-capture` · **Ворктри:** `/home/puflik/src/Plinth-journal-returned-capture`.
- **Основа:** `0fb347e3e3b387187400167489a2307fae04f43e` · **Коммит тестов:** `8c5e1a888373bc1d37bbbcf18f41190bdd29694c` (первый в ветке).
- **Откуда:** Astra max `journal-m110-design-20261230.md:103–153,270–279,332–346` и `journal-preview-post-20261230.md` в основном клоне.
- **Данные пользователя:** да, returned PLNJ до запуска Core; исключительно чтение.
- **Исследование и ревью:** `gpt-6-astra`, `max`, до реализации и после.
- **Планировщик:** фактически `gpt-6.1-sol`, `xhigh`, 2026-12-30; без дополнительных агентов.
- **Исполнитель:** планируется `gpt-6.1-sol`, `high`; bounded Rust/UniFFI по одобренному плану.
- **План до реализации:** НЕ ПРОВЕРЕН; production запрещён до отдельного допуска Astra max.

## Цель

Отдельный UniFFI-объект читает уже установленный абсолютный приватный root
`files/core` до запуска Core и предлагает прежний returned-journal summary
только для строго положительной формы: root содержит только `journal`,
а `journal` содержит `snapshot` и необязательный `tail`. Никаких записей,
классификации новой установки, восстановления или активации.

## Контекст

- Принятый чистый контракт: `core/ffi/src/returned_journal_preview.rs:1–118`.
- No-follow/identity защита и Android alias: `core/ffi/src/session.rs:248–273,433–554`;
  существующее ограничение размеров и проверки компонентов: `274–337`.
- Чистый preview имеет независимое Astra max post-review на исходном HEAD;
  его API и двадцать защищённых тестов не изменяются и не копируются сюда.
- Правила, процесс, роли и шаблон прочитаны; CODEX прочитан ограниченно
  (1–34,438–470). В назначенном worktree `graphify-out/graph.json` отсутствует;
  координатор уже выполнил query и сообщил, что граф устарел.
- Окна перед назначением по сообщению координатора: 37%/36%.
  В репозитории есть другие участники; чужие изменения не затрагивать.

## Решение

Экспортируется отдельный `#[derive(uniffi::Object)]`:

```rust
pub struct ReturnedJournalCapture { /* private root + owned preview */ }

#[uniffi::export]
impl ReturnedJournalCapture {
    #[uniffi::constructor]
    pub fn inspect(data_dir: String) -> Result<Arc<Self>, CoreError>;
    pub fn summary(&self) -> Result<ReturnedJournalSummary, CoreError>;
    pub fn recheck(&self) -> Result<bool, CoreError>;
}
```

Все экспортированные методы проходят через `panic::guard`. `inspect`
захватывает файловую систему в `ReturnedJournalInput`, вызывает принятый
`ReturnedJournalPreview::inspect` и хранит доверенный root с полученным Arc.
`summary` возвращает прежний неизменяемый summary. `recheck` без входных bytes
сам выполняет новый полный захват того же root и вызывает preview.recheck.
Ни true, ни false, ни Err не заменяют исходный захват и предложение.

Caller уже знает, что это приватный корень приложения; адаптер не доказывает
принадлежность Android package и не принимает URI/SAF/пользовательский выбор.
Абсолютный `data_dir` обязателен; пустой/относительный путь, NUL и исходные
компоненты `..` отклоняются до нормализации, а не исправляются в удобный root.
Не применять `create_dir_all`, `canonicalize`, открытие Core, Journal, Store,
SQLite или создание scratch/lock. Journal::open в защищённых тестах — только
построитель исходной fixture, до вызова проверяемого адаптера.

### Последовательность захвата

1. Проверить путь и существующие компоненты абсолютного пути без следования
   symlink: каждый компонент — существующий ordinary directory. Единственное
   исключение — уже принятый точный Android alias из `android_core_directory`:
   `/data/user/0/<package>/files/core`, где `/data/user/0` — symlink с ровно
   `/data/data` в read_link. Не разрешать произвольные alias, другие user IDs,
   вложенные package components и другие цели; дальнейшие компоненты проверять.
   Предки проверяются только через metadata: не перечислять содержимое /data
   или других директорий вне установленного приватного root. На каждом новом
   захвате повторить проверку исходного root и alias.
2. Ограниченно перечислить полный root: разрешена ровно одна запись `journal`.
   Она — ordinary directory, не symlink. Любые SQL/device/sidecar/lock/aside/tmp,
   неизвестные файлы, каталоги, не-UTF-8 имена, ошибки iterator/read_dir — отказ.
   Не собирать произвольное число имён: первое отклонение/лишний элемент
   прекращает операцию; никаких исключений для «безопасных» служебных записей.
3. Ограниченно перечислить весь `journal`: обязателен `snapshot`, допустим
   только необязательный `tail`. Не более двух уникальных известных имён.
   Отсутствие snapshot, пустые root/journal и недоступность — Err, без summary
   с нулями. Каждая присутствующая запись — ordinary file, nlink ровно один
   на поддерживаемом Unix; symlink, hardlink, FIFO, socket, device и каталоги
   отклоняются до чтения. Не скрывать неизвестную запись из выбранных bytes.
4. До любого payload allocation/open проверить размеры всех файлов и checked
   сумму: максимум 256 MiB вместе. Сохранить предел preview для source_id
   плюс имена — 4096 UTF-8 bytes; превышения дают Storage до разбора PLNJ.
   source_id стабильно обозначает первоначально выбранный root; не UUID,
   не journal ID и не полномочие на запись. Не использовать путь для второго
   скрытого чтения внутри preview.
5. Снимать bytes только read-only, NOFOLLOW и NONBLOCK на поддерживаемых
   Linux/Android ARM/aarch64/x86/x86_64, как `StartupSource::capture`.
   Проверять metadata до открытия, открытого descriptor, после чтения и пути
   после захвата: file type, dev/ino, nlink, размер, mtime/ctime. Читать максимум
   заранее проверенный размер плюс один byte обнаружения роста; short read,
   рост, allocation/read/metadata error — отказ. Никаких unbounded fs::read.
   На платформе без доказанной защиты — Storage, без обычного fallback.
6. Перед публикацией и после строгой инспекции повторно подтвердить identity
   всех компонентов и полную ограниченную опись root/journal, metadata файлов,
   отсутствие лишних объектов и стабильность прочитанного набора. Против
   изменения состава root/journal нужны также проверяемые признаки изменения
   самих директорий; одной проверки inode недостаточно. Дескриптор файла не
   должен незаметно читаться через подменённого предка. Конкретную защиту
   конкурентной замены директорий обязан подтвердить Astra max до кода.
7. Переместить ровно исходные имена и bytes в прежний preview без повторного
   открытия/ремонта/fallback. Повреждение и несовместимость отображает прежний
   preview. `recheck` повторяет весь захват, затем сравнивает source_id, имена
   и bytes через preview: изменённый корректный набор — false, недоступный/
   неоднозначный/невалидный — Err. Даже равенство не авторизует будущий confirm.

Разрешается минимальное добавочное `pub(crate)` существующим private helpers
session, их полям/методам только при фактическом переиспользовании; поведение
Core.open и startup preflight должно остаться побайтово прежним за вычетом
visibility. `refuse_equal_mark_conflict` не вызывать: он не является этим
адаптером и может создавать scratch для SQL probe. Не копировать старый
preflight как классификатор и не менять preview ради захвата.

## Инварианты

- Успех возможен только для полной однозначной положительной формы выше.
- Не создавать и не менять SQL/device/lock/aside/intent, каталоги, права и bytes.
- Пропавший источник не создаётся; валидное пустое состояние не новая установка.
- До payload allocation проверены все размеры; все ошибки доступа fail-closed.
- Никаких обычных fallback после неудачи no-follow или сомнительной стабильности.
- Объект не хранит Core/SQL/Journal/Store, durable intent и разрешение на запись.
- `recheck` действительно читает диск; summary и исходный выбор не обновляются.
- M110/E49 остаются открытыми; этот шаг не реализует recovery и не выпускает APK.

## Файлы

- **До Astra max менять:** этот файл, новый
  `core/ffi/src/returned_journal_capture_tests.rs`, единственное добавочное
  `#[cfg(test)] mod returned_journal_capture_tests;` в `core/ffi/src/lib.rs`.
- **После допуска Astra max исполнителю менять:** новый
  `core/ffi/src/returned_journal_capture.rs`; `core/ffi/src/lib.rs` только
  добавочные production mod/pub use; `core/ffi/src/session.rs` только
  минимальное visibility для перечисленного переиспользования без поведения;
  этот файл только в разделе «Отчёт исполнителя».
- **Не трогать:** всё остальное, в частности preview/его тесты, старые cfg и
  exports lib.rs, Core.open/прочую session-логику, sync/library, Android/SAF,
  Cargo.toml/Cargo.lock, CHANGELOG, tasks, decisions, AGENTS и планы проекта.
- **Защищённые тесты:** `core/ffi/src/returned_journal_capture_tests.rs` из
  опорного коммита; его точное cfg(test)-подключение и прежние lib.rs подключения
  нельзя изменять/удалять/глушить. Старые тесты тоже остаются неизменными.

## Тесты (написаны в коммите тестов)

1. Реальные snapshot+tail → точные числа `(2,0,0,true)`, повторный recheck,
   новый объект и полное равенство описи/bytes/прав до и после уничтожения.
2. Валидный пустой snapshot без tail → `(0,0,0,true)`, не классификация установки.
3. Отсутствующий root, tail без snapshot, пустые journal/root → отказ дважды;
   отсутствующая цепочка родительских директорий не создаётся.
4. Пустой/относительный/`..` путь → отказ без изменения существующего источника.
5. Каждый SQL/device/lock/aside/tmp/unknown объект root и лишний каталог → отказ.
6. Неизвестные journal entries, вложенный каталог и directory вместо snapshot/
   tail → отказ; инвентаризация не исключает служебные следы.
7. Symlink в предке, root, journal, snapshot и tail → отказ, targets сохранены.
8. Hardlink snapshot или tail с другим именем вне root → отказ.
9. FIFO snapshot → отказ без зависания; отдельный собственный test subprocess
   ограничен пятью секундами, при зависании убивается и собирается родителем.
10. Read-only root/journal/files → успех без lock/scratch и изменения прав.
11. PermissionDenied для journal/snapshot/tail → отказ; тест подтверждает
    предпосылку реальной недоступности и требует непривилегированного запуска.
12. Sparse single-file >256 MiB и aggregate >256 MiB при допустимых отдельных
    размерах → Storage. Проверка не выделяет большие buffers в test harness.
13. Повреждённые bytes → отказ, не repair/summary с нулевыми числами.
14. Recheck валидных других bytes при прежних summary/length/mtime → false;
    изменённый состав → false; новый lock → Err; исходный summary и захват
    сохраняются после false/Err, восстановленный исходник снова даёт true.
15. Исчезнувший root при recheck → повторный Err без создания root и без
    обновления исходного summary.

Это тесты filesystem границы, не повтор двадцати combinatorial тестов чистого
preview. На исходном HEAD единственный допустимый compilation RED — отсутствие
`crate::ReturnedJournalCapture`. Runtime успех этих сценариев будет проверен
только исполнителем после реализации; compilation RED этого не доказывает.
Гонки во время чтения, каждый syscall failure, Android alias и точное место
allocation нельзя честно считать покрытыми этими filesystem примерами:
до допуска требуется отдельная проверка ниже.

## Проверки

Из `core/`, логи только `/tmp`, общий target согласован координатором:

```sh
CARGO_TARGET_DIR=/home/puflik/src/Plinth-journal-ffi-expectations/core/target CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=2 cargo +1.98.1 test --locked --offline -p plinth-ffi --lib returned_journal_capture_tests -- --test-threads=1
```

Планировщик: `git diff --check`, формат нового test-файла через rustfmt 1.98.1,
точная allowlist и RED с логом `/tmp/plinth-capture-red.log`.
Исполнитель повторяет ту же команду после production (ожидаются все 15 PASS)
и согласует с координатором расширенные проверки и полный FFI.
Полную известную базу не объявлять зелёной: предоставленный и прочитанный
`/tmp/plinth-preview-full.log` содержит 290 PASS / 1 прежний FAIL
`startup_preflight_tests::m110_returned_snapshot_and_tail_without_sql_or_device_requires_choice_twice`.
Не запускать Android/release, не менять этот старый тест ради зелёного лога.

Независимая точная защита после реализации: `git diff <test SHA> HEAD --
core/ffi/src/returned_journal_capture_tests.rs` пуст. Из diff lib.rs разрешены
только новые mod/pub use; после их удаления его bytes должны совпадать с
опорой защиты. Diff session допускает только согласованное visibility.
Проверить, что не добавлены ignore/allow/expect/suppress или слабые assertions.

## Готово, когда

- До кода: этот конкретный план и test SHA прошли Astra max, вопросы ниже
  закрыты явным заключением; только затем координатор назначает исполнителя.
- После кода: API экспортирован, 15 новых тестов зелёные; данные/опись/права
  не меняются, no-follow/nonblocking/ограничения и recheck подтверждены.
- Точные protected bytes и прежнее поведение Core/preview сохранены;
  независимое Astra max post-review завершено, локальные логи/CI различаются.
- M110, durable recovery, SAF/Android gate и реальные reinstall циклы остаются
  отдельными задачами, не выдаются за результат этого шага.

## Остановиться и написать, если

- Защищённый тест сомнителен, требует root или требует ослабления.
- Нужна новая зависимость, изменение session-поведения или файл вне allowlist.
- Для symlink/TOCTOU/alias защиты недостаточно разрешённых existing helpers.
- Требуется новое продуктовое решение или неизвестный исход классификации.
- Проверки неожиданно упали дважды подряд (одна коррекция, затем стоп/отчёт).

## Отчёт исполнителя

- 2026-12-30: исполнитель фактически `gpt-6.1-sol` / `high`; ветка и worktree проверены, исходный рабочий diff пуст. Допуск Astra max прочитан в `journal-capture-pre-20261230.md:29–58` основного клона; опора защиты `8c5e1a8` сохранена. Окна координатора 76%/42%, постоянное разрешение; граф устарел, в worktree отсутствует.
- Реализация начата: отдельный fd-якорный reader, без переиспользования session и без его diff; platform flags сверяются с локальными headers. Все экспортированные операции охватываются panic::guard; preview и protected tests остаются неизменными.
- Исходный RED планировщика `/tmp/plinth-capture-red.log` прочитан: отсутствие ReturnedJournalCapture; полная база `/tmp/plinth-preview-full.log` — 290 PASS / 1 прежний M110 FAIL. Production реализован: каждый компонент закреплён O_PATH fd, child-операции через procfs, полные ограниченные описи, nlink/размеры до payload, bounded read и проверки до/после strict preview; session diff нулевой. Rustfmt применён только к новому production-файлу; cargo fmt --all -- --check PASS. Целевые 15/15 PASS (`/tmp/plinth-capture-targeted.log`); точная защита новых/прежних capture/preview tests, preview и session PASS, lib.rs после удаления ровно двух production строк побайтно равен опоре `8c5e1a8`; git diff --check PASS. Полная FFI: 305 PASS / 1 прежний M110 FAIL (`/tmp/plinth-capture-full.log`, 101.13 s); новых падений нет, M110 не исправлялся. Clippy `--locked --offline -p plinth-ffi --all-targets -- -D warnings` PASS (`/tmp/plinth-capture-clippy.log`). Все cargo команды использовали `+1.98.1`, согласованный общий CARGO_TARGET_DIR, DEBUG=0 и CARGO_BUILD_JOBS=2.
- Flags сверены с Linux x86_64/asm-generic и NDK 28.2 headers ARM/aarch64: O_PATH=010000000, O_NONBLOCK=04000; DIRECTORY/NOFOLLOW=040000/0100000 на ARM/aarch64 и 0200000/0400000 на x86/x86_64. Android точный alias проверяется через удерживаемые fd `/data/user`, сохраняет собственный O_PATH|NOFOLLOW fd, payload идёт только по обычной цепочке `/data/data`; остальные symlink отвергаются.
- Закреплённые File живут до финальной проверки после strict inspector; metadata payload проверяется до open, на открытом fd до/после bounded read, по имени и fd при обеих финальных валидациях. Root/journal проверяются по dev/ino/type/nlink/len/mtime/ctime с наносекундами; atime игнорируется. Все read_dir ограничены известными именами и доходят до EOF; предки не перечисляются. Первоначальный root сохраняется как source_id; summary/выбор не меняются при recheck true/false/Err.
- Без записи, новых зависимостей, unsafe, scratch/lock/Core/Store/Journal/SQLite или поведения session; production-файлы только новый адаптер и две добавочные строки lib.rs. Защитные tests/cfg прежние; новых ignore/allow/expect/suppress или ослабленных assertions нет. Первичный fmt --check обнаружил только формат нового файла; rustfmt применён до функциональных проверок. Коррекции production после тестов не потребовались.
- Ограничения: fault injection, directory races, Android alias/все ABI и syscall-error ветви не объявляются проверенными runtime-тестами; обязательны независимое Astra max post-review и отдельная Android-проверка координатора. После финальной проверки нет гарантии транзакционного filesystem snapshot; будущий confirm должен самостоятельно владеть bytes. M110/E49, durable recovery, merge/release и CI остаются вне результата. Push выполняет координатор.

## Ревью

_Ожидается Astra max; запуск исполнителя до допуска запрещён._

### Обязательные вопросы Astra до кода

1. Session проверяет identity директорий и NOFOLLOW последнего компонента,
   но это само по себе не доказывает отсутствие ABA-подмены предка во время
   path-based open. Подтвердить точный механизм no-follow всей цепочки и
   стабильности root/journal под гонкой; при нехватке helpers остановиться,
   не подменять доказательство повторным scan/mtime. Зависимости не расширять.
2. Подтвердить ограниченную полную повторную опись, проверку directory mutation
   и nlink до/после открытия, поведение при каждой ошибке доступа/изменении,
   архитектурные flags и точное переиспользование Android alias. Смена alias
   не должна молча разрешать произвольную symlink-цепочку.
3. Решить, достаточно ли code review этих ветвей либо до исполнения нужны
   отдельные детерминированные fault/race-тесты и разрешённые test seams.
   Текущие protected tests не притворяются детерминированной проверкой гонок.
   Если Astra дополняет защиту, coordinator фиксирует новый test SHA.
4. Подтвердить pre-allocation sum/checks до открытия первого payload и точный
   FFI panic boundary, неизменность чистого preview и старого startup поведения.

### Ход планировщика

2026-12-30, `gpt-6.1-sol`, `xhigh`: сверены исходный HEAD и чистая ветка;
прочитаны процесс, роли, шаблон, ограниченные разделы CODEX, заданное основание
и preview. В session найдены архитектурные NOFOLLOW flags для Linux/Android,
NONBLOCK против FIFO, проверки inode/device/mtime/ctime и ограниченный захват.
Подготовлены 15 filesystem-сценариев с независимой полной no-follow описью;
в lib.rs добавлено только новое cfg(test)-подключение. Первый прогон обнаружил
также setup-ошибку E0308 (Journal::open требует &Path); выполнена одна коррекция
аргумента fixture. Повторный прогон завершился exit 101 с единственной E0432:
отсутствует crate::ReturnedJournalCapture. Чистый допустимый compilation RED
подтверждён логом /tmp/plinth-capture-red.log; первый лог сохранён отдельно
в /tmp/plinth-capture-red-initial.log. Runtime новых тестов не выполнялся.
Rustfmt 1.98.1 --check и git diff --check PASS; точный byte guard подтвердил,
что после удаления единственного нового cfg(test)-подключения lib.rs совпадает
с исходным HEAD. Production, прежние тесты и зависимости не изменены.

Локальная опора защиты: `8c5e1a888373bc1d37bbbcf18f41190bdd29694c`; SHA-256 нового test-файла
`d14b93ea6fdb8608dbc3b62ed1c0c052da2ddc393d734f44c87d5faa0df32542`.
Тестовый коммит содержит ровно три назначенных файла; следующий docs commit
фиксирует этот SHA. Push, production и новые агенты не выполнялись.
