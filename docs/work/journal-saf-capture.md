# journal-saf-capture — строгий SAF-захват без Core

> Самодостаточное задание по решению Astra max от 2026-12-31.
> Исполнитель меняет только разрешённые production-файлы и «Отчёт исполнителя».

- **Ветка:** `work/journal-saf-capture`; **ворктри:** `/home/puflik/src/Plinth-journal-saf-capture`.
- **Основа:** `a616569f503739346c80d2077ef2b11e23453eca`; **коммит тестов:** `20fb37958874204a604c4362043b4f3c664c67f7` (первый в ветке).
- **Откуда:** `/home/puflik/src/Plinth/docs/work/journal-saf-design-20261231.md`, Astra max, 2026-12-31.
- **Данные пользователя:** да, read-only захват журналов до восстановления.
- **Исследование и независимое ревью:** `gpt-6-astra`, `max`.
- **Планировщик, фактически:** `gpt-6.1-sol`, `xhigh`.
- **Исполнитель:** `gpt-6.1-sol`, `high`; Kotlin I/O и алгоритм по принятому контракту.
- **План до реализации:** ОБЯЗАТЕЛЕН отдельный допуск Astra max по этому плану и RED-тестам; ещё не получен.

## Цель

Независимый компонент получает целый owned snapshot `.plinth/journal` существующего SAF-дерева либо явный отказ.
Повторная сверка никогда не заменяет прежнюю опору; Core, настройки и originals не изменяются.
Компонент пока никуда не подключается: UI, SAF picker, DI/startup и будущий FFI mapper вне задачи.

## Контекст

Прочитать `AGENTS.md`, `docs/work/README.md`, `AGENT_ROLES.md` и это задание.
Существующий layout: `backup/SafMirrorFolder.kt:32–65,170–210`; его чтение/запись не менять и не вызывать.
Генерированные типы/JNA разрешены только внутри пакета `ffi`; новый компонент их не импортирует.
Граф отстаёт от `a616569`; координатор проверил query, факты сверены с исходниками.

## Решение

Только три файла под `app/src/main/kotlin/io/github/puflik/plinth/backup/`:
`PlnmCapture.kt` (контракт/DTO), `StrictPlnmCapture.kt` (чистый алгоритм), `SafPlnmCapture.kt` (платформенный адаптер).
Публичные имена и сигнатуры ниже фиксированы для защиты; детали внутренней организации свободны.

```kotlin
interface PlnmCapture {
    suspend fun capture(tree: String, limits: CaptureLimits): CaptureResult
    suspend fun recheck(expected: CapturedPlnmSet): RecheckResult
}
data class CaptureLimits(
    val maxFiles: Int,
    val maxFileBytes: Long,
    val maxTotalBytes: Long,
    val maxTotalNameBytes: Long,
    val maxSourceIdBytes: Long,
    val maxListedEntries: Int,
    val maxMetadataBytes: Long,
)
sealed interface CaptureResult {
    data class Success(val snapshot: CapturedPlnmSet) : CaptureResult
    data class Failure(val reason: CaptureError) : CaptureResult
}
sealed interface RecheckResult {
    data object Match : RecheckResult
    data object Changed : RecheckResult
    data class Failure(val reason: CaptureError) : RecheckResult
}
enum class CaptureError {
    InvalidSource, MissingJournal, Unavailable, IncompleteSource,
    AmbiguousInventory, UnsupportedEntry, LimitExceeded, ChangedDuringRead,
}
// Не data class с mutable ByteArray в качестве публичной опоры.
// CapturedPlnmSet: val tree, rootId, plinthId, journalId, sourceId: String;
// val limits: CaptureLimits; fun files(): List<CapturedPlnmFile>.
// CapturedPlnmFile: val name, documentId: String; val bytes: ByteArray (защитная копия).
// Создание owned snapshot — внутри компонента; конструкторы не нужны caller.

interface PlnmReadPort {
    fun rootId(tree: String): String
    fun list(tree: String, parentId: String): PlnmListing
    fun open(tree: String, documentId: String): PlnmReadHandle
}
interface PlnmListing : java.io.Closeable {
    val loading: Boolean
    val error: Boolean
    fun next(): PlnmEntry?
}
data class PlnmEntry(
    val documentId: String?,
    val name: String?,
    val mimeType: String?,
    val flags: Int?,
    val size: Long?,
)
abstract class PlnmReadHandle : java.io.InputStream() {
    abstract fun checkError()
}
// Оба конструктора реализуют PlnmCapture:
// StrictPlnmCapture(port: PlnmReadPort)
// SafPlnmCapture(resolver: android.content.ContentResolver, io: CoroutineDispatcher)
```

Порт blocking, вызывается синхронно внутри capture; Android-адаптер исполняет весь I/O на переданном dispatcher.
`PlnmListing.next()` возвращает null только после полного успешного EOF; ошибки движения/колонок/закрытия бросаются.
`PlnmReadHandle` владеет единственным stream/descriptor; `checkError()` вызывается после EOF до close.
Android-адаптер не должен скрывать cursor extras или материализовывать unbounded список перед передачей алгоритму.
Чистые файлы не используют Android. Константы MIME/flags могут быть приватными локальными значениями.
Все limits обязательны, без defaults; отрицательные значения отвергать `require`, ноль допускается.

### Опись и ошибки

Допустим только корректный `content` tree URI с authority; никаких document/file/http URI.
Разрешать `.plinth`, затем `journal` полной описью каждого родителя; ровно один буквальный каталог.
Отсутствие после полной описи — MissingJournal; существующий пустой journal — Success с нулём файлов.
Все journal-файлы входят в snapshot, включая `.tmp`, marker и неизвестные имена; PLNM bytes здесь не декодировать.
Не trim/casefold/basename/нормализовать имена/ID; `/` и Unicode в именах — непрозрачный текст.
Пустые/null ID/имя/MIME, null flags, невалидный UTF-16, отрицательный известный size — IncompleteSource.
Дубликат имени или ID среди непосредственных siblings, дубликат целевого компонента, повтор ID в цепочке — AmbiguousInventory.
Каталог или virtual entry в journal — UnsupportedEntry; partial entry — IncompleteSource.
Нет обязательной колонки, null cursor, loading/error до И после обхода — IncompleteSource.
Null open, отзыв доступа/SecurityException, исчезнувший документ, query/read/checkError/close fault — Unavailable.
В plain-порте Android-null query моделируется исключением; адаптер обязан вернуть именно IncompleteSource.
EOF, не совпавший с известным size, — IncompleteSource, size=0 означает реальные ноль bytes.
Несовпадение последовательных полных описей или двух чтений — ChangedDuringRead, без retry/частичного результата.
Отмена бросает CancellationException; OperationCanceledException при активном Job — Unavailable, при отменённом — отмена.
Ошибки не содержат URI/имён/ID/bytes; enum reason достаточно, никаких логов содержимого.

### Алгоритм, владение и budgets

Один capture: полная L0 → чтение A всех файлов → полная L1 → чтение B всех файлов с byte/EOF-сравнением → полная L2.
Каждая опись заново разрешает всю цепочку; сравнивает ID цепочки и все journal name/ID/MIME/flags/size, порядок не важен.
Во втором чтении достаточно bounded буфера. Повторные reads обязательны даже при одинаковых metadata/mtime/count.
`sourceId` = конкатенация четырёх `UTF8-byte-length:value` для tuple(tree, rootId, plinthId, journalId).
Это идентификатор, не путь. Размер его UTF-8 проверяется отдельно; невалидный UTF-16 отвергается до кодирования.
Snapshot копирует входные bytes, выдаёт независимые bytes и контейнеры; caller не может изменить recheck-опору.
Recheck = новый полный capture(expected.tree, expected.limits); Success сравнить по цепочке, именам, IDs, bytes.
Успех иной → Changed, равенство с перестановкой → Match, отказ → Failure с причиной; expected всегда прежний.

Все суммы checked ДО сохранения строк/роста коллекции. maxFiles/maxTotalNameBytes — только journal-файлы.
maxTotalNameBytes = сумма UTF-8 name; maxListedEntries = все строки трёх уровней ОДНОЙ полной описи, со siblings.
maxMetadataBytes = UTF-8 rootId один раз + ID/name/MIME каждой строки этой описи; числовые поля фиксированной ширины.
Tree ограничивается maxSourceIdBytes; повтор rootId в строках считается также как metadata соответствующей строки.
Budget описей сбрасывается между L0/L1/L2, payload budgets — между A/B; не суммировать повторные чтения как новые файлы.
maxFileBytes ограничивает реальные bytes каждого файла, помещающегося в ByteArray; общий payload ≤ min(maxTotalBytes, 256 MiB).
Known size — только ранний отказ и сверка EOF; не allocation. Unknown/заниженный size не обходят limits.
Никаких readBytes, allocation по заявленному size, mapNotNull, oversized→пустой файл и busy loop при отсутствии прогресса.
Превышенный лимит — LimitExceeded; budgets ограничивают принимаемые данные, не обещают OOM-защиту/RSS ceiling.

### Android и отмена

DocumentsContract строит children/document URI из буквального tree и непрозрачного ID; query без selection/filter/limit.
Читать raw `openFileDescriptor(uri, "r", signal)`, без typed преобразований и write/grant API.
После EOF вызвать ParcelFileDescriptor.checkError; remote reliable-pipe error запрещает успех.
Query/open получают CancellationSignal; сигнал отменять при НАЧАЛЕ отмены, даже пока blocking-вызов ещё выполняется.
Проверять отмену между строками/чанками и перед успехом; отменённый вызов не возвращает Success.
Закрыть cursor/descriptor/stream при успехе/ошибке/отмене, включая поздний успешный open после отмены.
Без detached jobs/cache/resume; каждый новый вызов начинает полный захват. Ничего не создавать в дереве.
Match не разрешает восстановление/confirm/активацию/Core и не доказывает атомарность/добросовестность provider.

## Инварианты

- Нет partial snapshot, молчаливых пропусков или подмены ошибок пустым journal.
- Read-only originals; никаких grants/settings/private-state/FFI/Core/writer/startup.
- Точные bytes и IDs всего набора; изменения невыбранного marker тоже существенны.
- Закрытие ресурсов и отмена обязательны; expected и предыдущие snapshots неизменны после любого исхода.

## Файлы

**Менять:** только три новых production-пути:
- `app/src/main/kotlin/io/github/puflik/plinth/backup/PlnmCapture.kt`
- `app/src/main/kotlin/io/github/puflik/plinth/backup/StrictPlnmCapture.kt`
- `app/src/main/kotlin/io/github/puflik/plinth/backup/SafPlnmCapture.kt`

**Не трогать:** всё остальное, в частности зависимости, manifest, Core/Rust, MirrorFolder/SafMirrorFolder,
DI/UI/startup/settings/grants, tasks/CHANGELOG/decisions/AGENTS, существующие стражи, `core/target`, `.kotlin`.
В этом файле исполнитель редактирует только свой отчёт. Коммитит в work-ветку; merge/rebase/release запрещены.

**Защищённые тесты** (исполнителю не менять/не удалять/не глушить):
- `app/src/test/kotlin/io/github/puflik/plinth/backup/PlnmCaptureContractTest.kt`
- `app/src/test/kotlin/io/github/puflik/plinth/backup/PlnmCaptureBoundaryTest.kt`
- `app/src/androidTest/kotlin/io/github/puflik/plinth/backup/SafPlnmCaptureContractTest.kt`

## Тесты (планировщик)

JVM fake-port проверяет целый набор/пусто, ambiguity/unsupported/incomplete, точные/превышенные budgets,
unknown/ложный size и faults, порядок/метаданные/состав/bytes/IDs/цепочку между L0/L1/L2,
recheck после Changed/Failure/отмены, защитные копии, bounded проходы и закрытие ресурсов.
Boundary-guard проверяет наличие ровно новых компонентов, отсутствие Core/generated/JNA/writer/grants/settings/write API.
Android-test использует локальный ContentProvider через ContentResolver.wrap (AVD API ≥29, целевой AVD API 37),
не требует регистрации provider/manifest/новых зависимостей. Проверяет настоящие Cursor/PFD/extras/columns,
null query/open, read-only mode, remote error, I/O dispatcher, cancellation query/open/read и закрытие.
Это компонентный тест: обычный instrumentation startup приложения сам запускает Core и не доказывает pre-Core startup.
Исходное падение: новый API отсутствует; compile RED допустим только по зафиксированным выше сигнатурам.
Координатор выполняет Gradle RED/AVD; планировщик не запускает параллельный Gradle.

## Проверки

Из назначенного worktree, Java/SDK — `docs/work/LAPTOP.md`; не заменять source API/тесты временными заглушками.

```bash
./gradlew :app:testGithubDebugUnitTest --tests '*PlnmCaptureContractTest' --tests '*PlnmCaptureBoundaryTest'
./gradlew ktlintCheck detekt :app:lintGithubDebug
ANDROID_SERIAL=emulator-5554 ./gradlew :app:connectedGithubDebugAndroidTest -Pandroid.testInstrumentationRunnerArguments.class=io.github.puflik.plinth.backup.SafPlnmCaptureContractTest
git diff --check
git diff <коммит-тестов> -- app/src/test/kotlin/io/github/puflik/plinth/backup/PlnmCaptureContractTest.kt app/src/test/kotlin/io/github/puflik/plinth/backup/PlnmCaptureBoundaryTest.kt app/src/androidTest/kotlin/io/github/puflik/plinth/backup/SafPlnmCaptureContractTest.kt
```

Serial сверить с `adb devices`, использовать ТОЛЬКО эмулятор; телефон не трогать.
Для независимого baseline тестов повторно запускать нужную задачу с `--rerun` сразу после имени задачи.

## Готово, когда

Все три файла реализованы, защищённые тесты неизменны, JVM/AVD/ktlint/detekt/lint проходят; CI зелёный.
Astra max отдельно допущены план до кода и реализация после кода; координатор проверил file allowlist.
M110/E49 и подключение к восстановлению остаются открыты; этот компонент сам не активирует ничего.

## Остановиться и написать, если

Тест/контракт требует изменения, нужен путь вне allowlist, невозможно закрытие/отмена или проверки упали дважды подряд.
Исправление после первого падения одно; затем стоп, отчёт, коммит. Не ослаблять защиту ради зелёного.

## Отчёт планировщика

2026-12-31: фактически `gpt-6.1-sol`, `xhigh`; основание и границы сверены, API закреплён выше.
Новых production-файлов нет. Baseline по исходникам: все три новых API отсутствуют.
Координатор подтвердил свежие базовые Kotlin JVM/androidTest-сборки и последующий compile RED обеих Gradle-целей
без production API; это предусмотренное отсутствие новых объявлений, а не средовой сбой.
Логи координатора: `/tmp/plinth-saf-R6fA7dXM/{gradle-online,android-test-build,gradle-red,signatures}.log`.
Дополнительная независимая проверка типов двух тестов против временных объявлений контракта прошла;
она не является запуском тестов и не заменяет RED. Production-заглушки в ветку не добавлялись.
Планировщик Gradle не запускал; AVD исполнения нового компонента пока нет (реализации нет).
Статически проверены: branch/base, file allowlist, отсутствие production-файлов,
отсутствие suppression/ignore, UTF-8/переводов строк/длинных строк в Kotlin, `git diff --cached --check`.
Опорный коммит трёх защищённых тестов: `20fb37958874204a604c4362043b4f3c664c67f7`.
Второй локальный коммит меняет только это задание и закрепляет SHA; тесты относительно опоры неизменны.
План и защита готовы к обязательному Astra max review; это не разрешение исполнителю начинать код.
ktlint/detekt и runtime остаются обязательными после реализации; здесь они не запускались.

### Контрольная точка оформления защиты — 2027-01-01

Фактически планировщик `gpt-6.1-sol`, effort `xhigh`; изменены только три защищённых теста и этот отчёт.
Новая опора оформления трёх защищённых тестов: `48ea309de7c9e93fb8da8faf5e16902006d1ba79`; исходная опора `20fb37958874204a604c4362043b4f3c664c67f7` сохранена выше.
ktlint изменил оформление, порядок imports, trailing commas и добавил скобки вокруг прежних выражений ветвей `if` выбора bytes.
В `TestCursor.getExtras` общий `journal` вынесен наружу без изменения порядка и ленивости проверок `fault`/`late`.
Сверка токенов всех трёх файлов с прежней опорой (с учётом только этих эквивалентных скобок и вынесения) подтвердила неизменность утверждений, строковых литералов и последовательности.
Первый formatter выявил остаточные нарушения AndroidTest; единственный повторный согласованный formatter завершился `BUILD SUCCESSFUL`.
Логи: `/tmp/plinth-saf-R6fA7dXM/format-tests-first-planner.log` и `/tmp/plinth-saf-R6fA7dXM/format-tests.log`.
`git diff --check` чист; production относительно `b92c80b` неизменен; новых suppress/ignore нет.
Допуск Astra max до реализации получен: `/home/puflik/src/Plinth/docs/work/journal-saf-pre-20270101.md`; прежняя запись «ещё не получен» выше описывает исходную контрольную точку.
После изменений обязательны проверки координатора: Gradle/ktlint/detekt/lint, повтор JVM и Android, затем независимое итоговое ревью Astra max по новой опоре.
Планировщик эти проверки и push не выполнял; локальные коммиты не разрешают слияние или релиз.

## Отчёт исполнителя

2027-01-01: фактически `gpt-6.1-sol`, effort `high`, отдельный исполнитель без субагентов.
Допуск Astra max прочитан в `/home/puflik/src/Plinth/docs/work/journal-saf-pre-20270101.md`;
координатор подтвердил окна 19%/80%, исходный RED и устаревание графа.
Прочитаны инструкции, контракт и защищённые тесты; HEAD до кода `1305ea4`.
Созданы только три разрешённых production-файла: immutable DTO, bounded L0/A/L1/B/L2,
raw SAF с CancellationSignal и закрытием активного ресурса через cancellable continuation.
Remote error проверяется перед известным size. Ресурсы позднего open закрываются при отмене.
Первый quick.sh прошёл: компиляция настоящих main и семи androidTest, JVM 14/14.
Координатор сообщил первый AVD 7/7 и дополнительную проверку фактически начатого blocking read:
отмена закрывает stream до EOF, 15 отказов, 5 файлов + Rust, ноль записей.
По совокупности замечаний выполнена одна коррекция: journal budgets проверяются до роста коллекции;
EOF-проверки выделены, проверки отказов/URI упрощены для detekt, cleanup конструктора сохранён.
Согласованный formatter исключительно трёх новых main завершился BUILD SUCCESSFUL.
После коррекции quick.sh снова GREEN: компиляция трёх main и семи androidTest,
JVM 14/14; `git diff --check` чист, три защищённых теста относительно `20fb379` неизменны.
Единственная коррекция использована; дальнейших правок реализации исполнитель не делает.
Повторные Gradle/AVD/ktlint/detekt/lint выполняет координатор; их результаты здесь пока не заявляются.
Файлы вне allowlist, зависимости и защищённые тесты не изменены. Релизов, merge/rebase и push нет.
Локальный коммит включает только три production-файла и этот отчёт; push выполняет координатор.
Независимое итоговое Astra max review остаётся обязательным; граф отстаёт, не обновлялся.

## Ревью

_План до кода: не выполнено. Итоговое независимое ревью: не выполнено. Требуются Astra max._
