# Строгий SAF-захват копий до Core

Дата: 2026-12-31. Фактически: `gpt-6-astra`, effort `max`.
Основа проверена: `../Plinth-journal-plnm-preview`, `a616569f503739346c80d2077ef2b11e23453eca`, worktree чистый.
Основной checkout при начале: `d517c6c93c288a19d4bd40294131952f3ae71d0f`; граф отстаёт.
Назначение: предварительное решение для Sol `xhigh`; только этот отчёт, без кода/сборок/коммитов.

## Основание и минимальный этап

Прочитаны AGENTS/README/AGENT_ROLES, вводный CODEX, заданные диапазоны M110/PLNM; использованы graphify и android-clean-architecture.
`SafMirrorFolder.kt:45–64,170–189`: null stream пропускается, `readBytes()` неограничен, loading/error описи не проверяются.
`MirrorFolder` соединяет чтение с adopt/write; `SafMirrorFolder.adopt` сохраняет READ_WRITE. Новый читатель от них независим.
`core/ffi/src/plnm_preview.rs:15–31,70–87`: вход — source ID, имена и bytes; SAF document IDs и полноту описи Rust не проверяет.
Достаточный этап — реальный ContentResolver-адаптер и чистый тестируемый Kotlin capture/recheck, пока без подключения к приложению.
Не менять Core, Rust/форматы, UI, DI/startup, настройки, writer, grants, зависимости; M110/E49 остаются открыты.
Вызов использует уже доступное дерево; не запрашивает, не сохраняет и не отзывает никакие разрешения.
Содержимое PLNM здесь не декодируется: повреждённые bytes передаются полностью; семантическая проверка остаётся принятому Rust API.

## Контракт и новые пути

Все production-пути относительно `app/src/main/kotlin/io/github/puflik/plinth/`:
- `backup/PlnmCapture.kt`: интерфейс, собственные DTO, явные limits и sealed ошибки; без Android/generated/JNA.
- `backup/StrictPlnmCapture.kt`: чистый алгоритм с узким read-only портом описи/потока; порт возвращает управляемые закрываемые ресурсы.
- `backup/SafPlnmCapture.kt`: ContentResolver/DocumentsContract, dispatcher и преобразование платформенных ошибок; без Core-зависимостей.
Публично: `suspend capture(tree: String, limits: CaptureLimits): CaptureResult`.
Повтор: `suspend recheck(expected: CapturedPlnmSet): RecheckResult`; источник и limits берутся из сохранённого expected.
CaptureResult — целый owned snapshot либо Failure; RecheckResult — Match, Changed либо Failure; отмена выбрасывает CancellationException.
Snapshot хранит буквальный tree, IDs root/.plinth/journal, все пары name/documentId и bytes, исходные limits; наружу не отдаёт изменяемую опору.
Не использовать публичный data class с доступным mutable ByteArray как опору; экспорт файлов возвращает независимые копии.
`sourceId` — детерминированное однозначное length-prefixed кодирование tuple(tree, rootId, plinthId, journalId), не путь для открытия.
Будущий mapper только в `ffi` передаст весь snapshot в `PlnmInput`; добавлять его в этот этап не требуется.
Rust `PlnmPreview.recheck` дополнит SAF-сверку; самостоятельно он не обнаружит смену documentId при прежних имени/bytes.

## Область и строгая опись

Используется существующий layout `MirrorFolder`: выбранное дерево → `.plinth/journal`; без угадывания других корней и создания каталогов.
«Полный» здесь — каждый непосредственный элемент journal; содержимое посторонних ветвей выбранного дерева не читается.
Разрешить каждый компонент через полную bounded опись родителя; ровно один подходящий каталог, буквальные имена, неизменные IDs.
Отсутствующий путь после успешной описи — MissingJournal; нулевая полная опись существующего journal — отдельный пустой snapshot.
Пустой snapshot не означает допустимость восстановления: существующий Rust inspector отвергает пустой набор.
Никаких фильтров расширения/MIME копии: прочитать все файлы, включая .tmp, неизвестные имена и невыбранные копии/markers.
Вложенный каталог, virtual/partial document внутри journal — отказ UnsupportedEntry/IncompleteSource, а не пропуск или рекурсия.
Требовать корректные ID, displayName, MIME и flags; null/отсутствующая обязательная колонка, пустое имя/ID, дубликат имени или ID — отказ.
Дубликаты целевого компонента пути и повтор ID в цепочке каталогов — неоднозначность; чужие siblings не становятся PLNM-входом.
Имена/ID не trim/casefold/basename/Unicode-normalize, не интерпретировать как файловые пути; невалидный UTF-16 отвергать до UTF-8-преобразования.
URI допускается только корректный content tree с authority; document URI строится DocumentsContract из tree и непрозрачного ID.
Query без selection/limit/filter; пройти cursor до конца; null cursor, ошибка движения/колонок/закрытия не дают пустой успешный список.
Проверить extras до и после обхода: EXTRA_LOADING=true или сообщённый EXTRA_ERROR означают неполную опись, даже если строки есть.
Размер может отсутствовать; отрицательный известный размер — ошибка, нулевой — известные ноль bytes, не обозначение неизвестности.

## Алгоритм, лимиты и повтор

Один capture: полная опись L0 → чтение A всех файлов → полная L1 → повторное чтение всех bytes со сравнением A → полная L2.
L0/L1/L2 должны совпасть по разрешённой цепочке и всему journal (имена, IDs, тип, признаки partial/virtual, известные размеры); порядок несущественен.
Во втором чтении сравнивать каждый байт и EOF, достаточно bounded буфера; одинаковые metadata/mtime/counts не заменяют чтение.
Смена состава/ID/имени/bytes или размера во время capture — ChangedDuringRead; ни частичного snapshot, ни автоматического retry.
Recheck выполняет новый полный capture с прежними limits, затем сравнивает всю цепочку, имена, IDs и bytes с expected.
Успешный иной snapshot → Changed; неудачный захват → Failure; перестановка → Match; expected неизменен после любого исхода.
Caller задаёт без defaults: maxFiles, maxFileBytes, maxTotalBytes, maxTotalNameBytes, maxSourceIdBytes, maxListedEntries, maxMetadataBytes.
Последние два ограничивают все строки и UTF-8 metadata root/.plinth/journal за одну полную опись, включая посторонних siblings.
Остальные budgets применяются к каждому целому snapshot; три описи и два чтения фиксированы, бесконечных повторов нет.
Суммы checked, до сохранения строк/роста коллекций; отдельный файл помещается в ByteArray, общий payload ≤ min(caller, прежние 256 MiB).
Проверять реальные bytes по мере чтения, до увеличения буфера; known size только ранний отказ/проверка EOF, не основание безусловной allocation.
Unknown/заниженный size не обходит per-file/aggregate limits; EOF раньше known size, лишние bytes и read/close failures дают отказ.
Нет unbounded readBytes, allocation по заявленному size, oversized→пустой файл или mapNotNull; отсутствие прогресса потока не порождает busy loop.
Сохранённый snapshot и временные копии увеличивают RSS: budgets ограничивают принимаемые данные, не обещают жёсткий предел памяти/OOM-защиту.

## Ресурсы, отмена и ошибки

Android I/O только на переданном dispatcher; query/open с CancellationSignal, проверка coroutine cancellation между строками/чанками и перед успехом.
Для точных bytes — raw `openFileDescriptor(uri, "r", signal)`; никакого typed MIME-преобразования, write-mode или openOutputStream.
После EOF проверить remote error через ParcelFileDescriptor.checkError до закрытия; обычный EOF не должен скрывать сообщённый сбой провайдера.
Cursor/descriptor/stream закрыть при успехе, отказе и отмене; учесть гонку отмены с поздним успешным open и одно владение ресурсом.
CancellationSignal отменять при начале отмены coroutine, не только при её завершении; активный ресурс закрывать, не оставлять detached jobs.
CancellationException не заворачивать в Failure; OperationCanceledException при отменённом Job переводить в отмену, иначе в ошибку чтения.
Категории минимум: InvalidSource, MissingJournal, Unavailable, IncompleteSource, AmbiguousInventory, UnsupportedEntry, LimitExceeded, ChangedDuringRead.
SecurityException/отзыв доступа, null open, исчезновение документа и I/O failure никогда не равны отсутствию файлов; сообщения без URI/имён/bytes.
Каждый вызов независим, без cache/resume; обрыв процесса теряет только временный snapshot, originals/private state не меняются.
Повтор после сбоя начинается с новой описи; новое содержимое не заменяет опору прежнего предложения.

## Защищённые тесты и границы допуска

Планировщик создаёт `app/src/test/kotlin/io/github/puflik/plinth/backup/PlnmCaptureContractTest.kt` с fake-портом и управляемыми ресурсами.
Плюс `.../backup/PlnmCaptureBoundaryTest.kt`: запрет Core/generated/JNA, writer/settings/grant/write APIs в новых файлах; существующие стражи неизменны.
Android-защита: `app/src/androidTest/kotlin/io/github/puflik/plinth/backup/SafPlnmCaptureContractTest.kt` с локальным тестовым provider/resolver.
Проверить адаптер на эмуляторе: реальные cursor extras/columns, null query/open, read-only mode, cancellation и закрытие; зависимости не добавлять.
Обычный app startup сам запускает Core: такой instrumentation-процесс не доказывает pre-Core достижимость; здесь доказывается независимость компонента.
Обязательные кейсы: полный набор/.tmp/неизвестное имя, пусто против недоступности, duplicate/alias/virtual/partial/subdir, loading/error/late cursor fault.
Точные и превышенные лимиты, неизвестный/ложный size, короткий поток/ошибка после bytes/remote pipe error; отмена на query/open/read/возврате.
Изменение невыбранного файла/marker, состава, цепочки, имени, ID при тех же bytes; перестановки; изменения между L0/L1/L2 и чтениями.
Мутация экспортированного DTO, повтор после Failure/Changed/отмены, неизменные originals/settings/grants; все ресурсы закрыты.
До реализации Astra max проверяет план и RED-тесты; при дополнении защиты обновляется её baseline commit; этот отчёт не заменяет допуск.
Предлагаемые проверки: targeted JVM/стражи, ktlint/detekt по проекту, targeted androidTest с явным ANDROID_SERIAL эмулятора; здесь ничего не запускалось.

## Ограничения достоверности

SAF ID непрозрачен; документ может иметь несколько родителей, а raw stream быть pipe: POSIX ordinary-file/no-symlink так не доказываются.
Повторное равенство не даёт атомарного snapshot/lock: провайдер может скрыть строку, солгать о полноте, изменить и вернуть bytes между чтениями.
Зависший/не соблюдающий отмену провайдер не обязан завершиться к deadline; после наблюдаемой отмены успешный результат запрещён.
Match означает совпадение наблюдаемых полных наборов в рамках контракта провайдера; не разрешает confirm/recovery/активацию или открытие Core.
Проверены публичные контракты: [описи и extras](https://developer.android.com/reference/android/provider/DocumentsContract), [IDs/flags](https://developer.android.com/reference/android/provider/DocumentsContract.Document), [query/open](https://developer.android.com/reference/android/content/ContentResolver), [remote errors](https://developer.android.com/reference/android/os/ParcelFileDescriptor).
Финальная проверка ограничена этим проектным решением и его diff; production/tests не изменены, опорные тестовые коммиты прежние.
