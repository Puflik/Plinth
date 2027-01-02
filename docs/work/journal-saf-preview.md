# journal-saf-preview — целый SAF-снимок в Rust preview

> Задача по docs/work/TEMPLATE.md; исполнитель меняет только свой отчёт.
> До отдельного ревью плана Astra max production не разрешён.

- **Ветка:** work/journal-saf-preview; **ворктри:** C:\claude\Plinth-journal-saf-preview.
- **Основа:** a6bdd55c92a059dedee4444f1f256f03d22711b0, прежняя work/journal-backup-path, не main.
- **Коммит тестов:** fbe02e6cdfe37e3c75b9399c64733ce23bc030c4 — первый коммит ветки после базы, семь новых файлов.
- **Откуда:** утверждённое решение C:\claude\Plinth\docs\work\journal-saf-preview-design-20270102.md.
- **Данные пользователя:** да, read-only проверка переносимых журнальных копий.
- **Исследование и ревью:** gpt-6-astra / max.
- **Планировщик фактически:** gpt-6.1-sol / xhigh, 2027-01-02.
- **Исполнитель:** gpt-6.1-sol / xhigh, сквозной SAF/UniFFI и отмена.
- **План до реализации:** ожидается отдельное Astra max ревью плана, RED и защиты; допуск решения не заменяет его.

## Цель

Добавить независимый read-only мост пакета ffi: весь CapturedPlnmSet проходит настоящий строгий Rust preview, возвращает собственную summary и допускает повторную сверку с неизменной исходной опорой. Компонент не активирует источник и не изменяет данные.

## Контекст

Прочитать только указанные небольшие файлы:

- app/src/main/kotlin/io/github/puflik/plinth/backup/PlnmCapture.kt — DTO, владение и internal compare.
- app/src/main/kotlin/io/github/puflik/plinth/backup/StrictPlnmCapture.kt — capture/recheck и каноническая сортировка.
- app/src/main/kotlin/io/github/puflik/plinth/ffi/CoreFailure.kt и app/src/main/kotlin/io/github/puflik/plinth/core/AppError.kt — категории ошибок.
- core/ffi/src/plnm_preview.rs — inspect, summary, recheck, strict и Rust-limits; не менять.
- generated Kotlin в app/build/generated/uniffi/kotlin/io/github/puflik/plinth/ffi/generated/plinth_ffi.kt: искать объявления PlnmPreview, PlnmFile, PlnmInput, PlnmPreviewLimits, PlnmSummary, PlnmFileSummary, PlnmRelation; читать диапазоны, не весь файл.
- Три новые защиты ниже; старый FfiBoundaryTest остаётся действующим.

Решение Astra max прочитано планировщиком; обязательный контракт перенесён ниже. Координатор сверил CODEX и граф: граф отстаёт; в этом worktree graph.json отсутствует. Основной checkout содержит исходный допуск и journal-saf-preview-checks-20270102.md; их отсутствие в ветке не меняет записанный здесь контракт.

## Решение

Публичный Kotlin API, без generated/JNA типов:

~~~kotlin
class PlnmPreviewBridge(capture: PlnmCapture, worker: CoroutineDispatcher) {
    suspend fun inspect(snapshot: CapturedPlnmSet): PlnmInspectResult
}

sealed interface PlnmInspectResult {
    data class Ready(val proposal: PlnmProposal) : PlnmInspectResult
    data class Failure(val reason: PlnmPreviewFailure) : PlnmInspectResult
}

class PlnmProposal internal constructor(/* owned baseline, summary, dependencies */) {
    fun summary(): PlnmPreviewSummary
    suspend fun recheck(): PlnmProposalRecheck
}

sealed interface PlnmProposalRecheck {
    data object Match : PlnmProposalRecheck
    data object Changed : PlnmProposalRecheck
    data class Failure(val reason: PlnmPreviewFailure) : PlnmProposalRecheck
}

sealed interface PlnmPreviewFailure {
    data class Capture(val error: CaptureError) : PlnmPreviewFailure
    data class Native(val problem: CoreProblem) : PlnmPreviewFailure
    data object Bridge : PlnmPreviewFailure
}

enum class PlnmPreviewRelation {
    NAMED_SUPERSEDED,
    CONTAINED_IN_NAMED_SUPERSEDED,
    UNCLASSIFIED,
}

data class PlnmPreviewFileSummary(
    val name: String,
    val writtenAtMillis: Long,
    val likes: ULong,
    val playlists: ULong,
    val plays: ULong,
    val relation: PlnmPreviewRelation,
)

data class PlnmPreviewSummary(
    val files: List<PlnmPreviewFileSummary>,
    val superseded: List<String>,
)
~~~

Параметры внутреннего конструктора PlnmProposal описательные: публично конструировать предложение нельзя; его внутреннюю форму выбирает исполнитель в двух разрешённых production-файлах. Экспорт summary каждый раз копирует контейнеры, включая superseded; native summary копируется до закрытия handle.

Разрешён только маленький internal seam — дополнительный конструктор PlnmPreviewBridge:

~~~kotlin
internal constructor(
    capture: PlnmCapture,
    worker: CoroutineDispatcher,
    nativeInspect: (PlnmInput, PlnmPreviewLimits) -> PlnmPreview,
)
~~~

Generated-типы есть только в параметрах internal-конструктора внутри ffi. Production-конструктор с двумя аргументами всегда делегирует настоящему PlnmPreview.inspect. Seams не подключаются к DI/startup. JVM fake наследует PlnmPreview(NoHandle), переопределяет summary/recheck и наблюдает uniffiIsDestroyed; Android observer делегирует настоящему PlnmPreview.inspect.

Алгоритм inspect:

1. На переданном worker проверить отмену, преобразовать весь snapshot.files() в PlnmInput: буквальный sourceId, полные имена и все bytes без изменения, отбора или декодирования Kotlin.
2. Передать четыре budgets только из snapshot.limits: maxFiles, maxTotalBytes, maxTotalNameBytes, maxSourceIdBytes → ULong без промежуточного сужения; нули не заменять defaults.
3. Создать nativeInspect(input, limits).use, получить полную summary и перевести все relations/числа/порядок в собственные DTO внутри native scope.
4. Закрыть native до возврата из withContext; проверить отмену после тяжёлых вызовов и перед выдачей Ready. В scope handle нет suspend-вызовов.
5. Proposal сохраняет immutable исходный snapshot, независимую summary и зависимости повторного чтения; не хранит native handle и не имеет публичного close.

Алгоритм recheck:

1. Ровно один capture(expected.tree, expected.limits) на попытку; capture.recheck(expected) не используется.
2. Capture Failure → точный Capture-failure, без нового native handle.
3. При Success тот же новый snapshot используется для expected.compare(captureResult) и для PlnmPreview.recheck(currentInput). Для нового локального native объекта baseline input и limits снова берутся из исходного snapshot.
4. Успешный capture всегда проходит Rust strict через настоящий recheck, включая SAF Changed. Повреждение, unsupported или пустой набор → Native-failure, не Changed.
5. После успешного strict Match возвращается только при SAF Match и Rust true; любое другое сочетание → Changed.
6. Native закрывается в той же worker-попытке. Changed/Failure/отмена не меняют baseline, limits или summary. Возврат исходного набора снова может дать Match; параллельные вызовы имеют собственные попытки/handles.

CoreException передаётся по существующему CoreProblem: Storage→STORAGE, Network→NETWORK, Parse→PARSE, Unavailable→UNAVAILABLE, Internal→INTERNAL. Не распознавать Unsupported/ResourceLimit по текстам: Rust уже объединяет их в STORAGE. Неожиданный Exception моста → Bridge без cause/строк/URI/bytes. CancellationException перебрасывается отдельно; перед выдачей ошибки также ensureActive, отмена не превращается в успех или failure DTO.

## Инварианты

- Полнота исходного capture сохраняется; .tmp, неизвестные имена, marker и невыбранные копии не отбрасываются.
- Новый SAF snapshot проверяется Rust и сравнивается SAF совместно: Rust не видит documentId, поэтому один Rust true недостаточен.
- Все четыре budgets исходные; UTF-8 учитывает существующий capture/Rust, Kotlin не подменяет его String.length.
- Long millis MIN/MAX, ULong counts MAX, три relations и порядок superseded не сужаются, не суммируются и не сортируются мостом.
- Native handle принадлежит одному вызову, закрывается при summary/recheck/mapping failure и наблюдаемой отмене.
- Нет Core/open/adopt, записи, grant/settings/UI/DI, автоматического retry/cache или постоянного состояния.
- Успешный preview/recheck не разрешает восстановление, запись, активацию и не обещает атомарную блокировку источника.
- Отмена не прерывает уже начатый синхронный Rust и не гарантирует deadline неисправного SAF; после её наблюдения Ready/Match не публикуются.
- 256 MiB payload не равны пределу RSS: Kotlin/JNA/Rust имеют дополнительные копии; OOM/allocator abort не объявляются восстановимыми.

## Файлы

**Менять исполнителю — только новые production-файлы:**

- app/src/main/kotlin/io/github/puflik/plinth/ffi/PlnmPreviewBridge.kt.
- app/src/main/kotlin/io/github/puflik/plinth/ffi/PlnmPreviewModels.kt.
- docs/work/journal-saf-preview.md — только «Отчёт исполнителя».

**Не трогать:** всё остальное, включая старые Core/capture-файлы, Rust, generated Kotlin, зависимости/Gradle/manifest, существующие protected tests, UI/DI/startup/grants/writers, CHANGELOG.md, tasks*.md, docs/decisions.md, AGENTS.md и docs/plan.

**Защищённые тесты и assets** из опорного коммита; не изменять, не удалять, не подавлять и не ослаблять:

- app/src/test/kotlin/io/github/puflik/plinth/ffi/PlnmPreviewBridgeContractTest.kt.
- app/src/test/kotlin/io/github/puflik/plinth/ffi/PlnmPreviewBridgeBoundaryTest.kt.
- app/src/androidTest/kotlin/io/github/puflik/plinth/ffi/SafPlnmPreviewContractTest.kt.
- app/src/androidTest/assets/plnm-preview/preview-0.plnm.
- app/src/androidTest/assets/plnm-preview/preview-1.plnm.
- app/src/androidTest/assets/plnm-preview/preview-2.plnm.

Внутренние helper/provider находятся в указанных новых тестовых файлах. Генератор, probe и build/plinth-preview-check не входят в Git. Изменения baseline после ревью принадлежат планировщику/ревьюеру и требуют нового хеша до исполнения.

## Происхождение fixtures

Координатор создал synthetic файлы в build/plinth-preview-check из Journal::open, record_all_at, snapshot и mirror::encode текущей базы; подготовка истории/плейлиста/лайков повторяет core/ffi/src/plnm_preview_tests.rs, пользовательские файлы не читались. Подготовка в Android не открывает Core. Координатор отдельно прогнал настоящий Rust strict::inspect_plnm: все три файла, отношения, числа, даты и superseded совпали; пустой и с обрезанной третьей копией наборы отвергнуты (локальный probe.log).

Планировщик только побайтно скопировал assets, bytes не менял. Provider задаёт имена отдельно: .tmp для marker и .unknown для предка, не меняя payload.

| Asset | Bytes | Provider name | Millis | Likes / playlists / plays | Relation |
|---|---:|---|---:|---|---|
| preview-0.plnm | 457 | z-маркер.tmp | 9223372036854775807 | 2 / 0 / 0 | UNCLASSIFIED |
| preview-1.plnm | 428 | 01010101-0101-0101-0101-010101010101.journal (1) | -9223372036854775808 | 1 / 1 / 1 | NAMED_SUPERSEDED |
| preview-2.plnm | 332 | Прошлое (2).unknown | -1 | 1 / 1 / 1 | CONTAINED_IN_NAMED_SUPERSEDED |

SHA-256 исходных и защищённых копий должны совпадать:

- preview-0.plnm: 6eb09be295fb6bf29cfac2d8c86d71ef2944a6b2e5d8558d2f91ba7355ba6317.
- preview-1.plnm: 1dc5a8b7d6aa9472ab3c170057b8101d64aef0f36f586b12064efb2dd3b3adae.
- preview-2.plnm: c9259d849a592c4fd8d704f2b81bb0f707751b734fd1406404f569695264d0b6.

Native summary order: named copy, marker, ancestor. Superseded, точно по порядку:
01010101-0101-0101-0101-010101010101,
04040404-0404-0404-0404-040404040404,
09090909-0909-0909-0909-090909090909.

## Тесты (написаны в коммите тестов)

| Защита | Вход → ожидаемый результат |
|---|---|
| JVM mapper | Три буквальных имени, включая путь/Unicode/пробелы, opaque sourceId с NUL, все bytes → точный полный PlnmInput; большие и нулевые limits → точные ULong |
| JVM DTO | Три relations, millis MIN/MAX, ULong MAX в каждом счётчике, произвольный порядок → точный перевод; мутация native/export containers и экспортированных bytes не меняет опору |
| JVM единая сверка | Один новый capture с исходными аргументами, SAF Changed, новые bytes → Rust recheck именно нового набора; новый native создаётся из исходной опоры/limits |
| JVM повтор | documentId-only / chain/source change / Rust false → Changed; восстановленная исходная опора снова Match |
| JVM ошибки | Все CaptureError без native allocation; пять CoreException на create/summary/recheck → точная категория; неожиданный summary Exception → чистый Bridge; последующий повтор работает |
| JVM lifecycle | NoHandle observer закрыт при inspect/recheck, ошибке и отмене; cancellation до вызова, при SAF-await, после native create/recheck, перед возвратом dispatcher; CancellationException не подменяется |
| JVM worker | Capture, native factory, summary/recheck выполняются на явно переданном worker |
| JVM стражи | Два новых production-файла существуют, не тянут запрещённые API; публичные методы не раскрывают generated/JNA; Proposal не AutoCloseable |
| Android реальный путь | Локальный provider через ContentResolver.wrap → SafPlnmCapture → bridge → реальный Rust, включая production-default factory; точная summary |
| Android единый повтор | Перестановка provider описи → Match, ровно 9 queries и 6 reads на полный capture; ID-only, удаление невыбранной копии, переименование, смена journalId → Changed; исходный набор снова Match |
| Android strict | Другая повреждённая копия и целый пустой capture → Native(UNAVAILABLE) при inspect/recheck, даже при SAF Changed; никакого success-prefix |
| Android capture | Null query, loading, read failure → точные Capture-failure, без дополнительных native handles |
| Android limits | Уже целый capture с намеренно меньшими snapshot limits → Native(STORAGE), включая нулевые budgets и недостаток UTF-8 имени/sourceId |
| Android ресурсы | Все native handles uniffiIsDestroyed, курсоры/PFD закрыты, provider видит только r и ноль writer/call действий |

Android budgets-кейс клонирует уже целый снимок через internal-конструктор только в защите: проверяет невозможность моста подменить budgets defaults. Публичный inspect по-прежнему принимает только CapturedPlnmSet.

До production ожидается compile-RED только по отсутствующим новым объявлениям из этого контракта. Прочие compile/style ошибки тестов необходимо исправить планировщику до допуска, не передавать исполнителю как RED. Сборка test APK не считается Android-прогоном.

## Проверки

PowerShell, cwd только назначенного worktree; JDK 21 и SDK по README, никаких релизов:

~~~powershell
$env:JAVA_HOME = 'C:\Program Files\Android\openjdk\jdk-21.0.8'
.\gradlew.bat :app:compileGithubDebugUnitTestKotlin :app:compileGithubDebugAndroidTestKotlin
.\gradlew.bat :app:testGithubDebugUnitTest --rerun --tests 'io.github.puflik.plinth.ffi.PlnmPreviewBridge*' --tests 'io.github.puflik.plinth.ffi.FfiBoundaryTest' --tests 'io.github.puflik.plinth.backup.PlnmCaptureBoundaryTest'
.\gradlew.bat ktlintCheck detekt lintGithubDebug
~~~

После GREEN JVM и статики собрать с реальным Rust .so и выполнить Android на заранее выбранном API 30+ AVD; переменную задаёт координатор фактическим emulator serial, никогда серийным номером телефона:

~~~powershell
.\gradlew.bat :app:assembleGithubDebug :app:assembleGithubDebugAndroidTest
$env:ANDROID_SERIAL = '<verified-emulator-serial>'
.\gradlew.bat :app:connectedGithubDebugAndroidTest --rerun '-Pandroid.testInstrumentationRunnerArguments.class=io.github.puflik.plinth.ffi.SafPlnmPreviewContractTest'
~~~

Проверить упакованный .so для ABI эмулятора и фактический instrumentation-результат, не только Gradle cache/APK. Обычный instrumentation запускает application: эти тесты доказывают независимость компонента и read-only путь, не pre-Core startup. M110/E49, общий CI и приёмка всей цепочки остаются отдельными.

Перед коммитом git diff --check; координатор после кода сравнивает каждый защищённый путь с baseline и проверяет старые baselines без изменений. Разрешён только локальный commit этой ветки; push, сборки, статика и AVD в этапе подготовки выполняет координатор.

## Готово, когда

- Отдельное Astra max ревью плана/защиты/RED явно разрешило production.
- Все 23 новых теста и действующие FfiBoundary/PlnmCaptureBoundary проходят, protected diff пуст.
- ktlint/detekt/lint и фактический targeted Android на API 30+ с реальным Rust зелёные.
- Изменены только два новых production-файла и отчёт; все старые компоненты/форматы/dependencies неизменны.
- Независимое Astra max ревью итогового diff выполнено; разрешение на слияние всей recovery-цепочки этим не подразумевается.

## Остановиться и написать, если

- Защищённый тест, synthetic fixture или новый API кажется неверным.
- Требуется менять файл вне списка, старый capture, Rust/generated, DI или ownership-модель.
- Нужна отложенная активация/запись/adopt/обход M110/E49.
- Проверки падают второй раз после одной попытки исправления.
- Нет отдельного допуска Astra max к production либо реального AVD/Rust прогона для финальной приёмки.

## Отчёт планировщика

2027-01-02, фактически gpt-6.1-sol / xhigh. Прочитаны AGENTS/README/AGENT_ROLES/TEMPLATE и ограниченный CODEX. Выборочно сверены Capture/compare, generated NoHandle/AutoCloseable/unsigned DTO и категории Rust strict. Подготовлены 14 JVM-контрактов, два стража, семь Android-контрактов и три побайтно скопированных synthetic assets. Production/старые тесты не изменены; дополнительные агенты, сборки и push не запускались.

Координатор на подготовленной защите подтвердил обе compile-RED из-за отсутствующих типов нового моста, ktlint и detekt зелёные после форматирования. Исходный API отсутствует на a6bdd55. Усиление wide limits внесено после этой проверки; координатор повторяет проверки на окончательной опоре. Android execution/lint ещё не выполнялись на новом production: его пока нет. Логи координатора: build/plinth-preview-check/early-red.log, format.log, plan-red.log (до усиления); baseline-red.log создаётся координатором после фиксации опоры. Опора защиты: fbe02e6cdfe37e3c75b9399c64733ce23bc030c4; настоящий docs-коммит фиксирует её отдельно. Все три SHA-256 assets совпали с исходными; staged diff --check чистый. Проверка cancellation сохраняет исходное исключение либо его original cause при стандартном stacktrace recovery coroutines. Последующие проверки baseline-red.log выполняет координатор; их результат не приписывается этому этапу.

## Отчёт исполнителя

2027-01-02, фактически gpt-6.1-sol / xhigh. Реализация после отдельного допуска Astra max из journal-saf-preview-pre-20270102.md на b61254c; protected baseline fbe02e6. Добавлены только PlnmPreviewModels.kt и PlnmPreviewBridge.kt: полный буквальный snapshot и четыре исходных budgets передаются в Rust; DTO сохраняют ширину чисел, relations, порядок и независимость контейнеров. Proposal держит неизменную опору через собственную операцию повтора, не хранит native handle. Повтор делает один capture, совместно проверяет SAF identity и настоящий Rust strict, всегда закрывает локальный native handle до возврата worker. Отмена перебрасывается отдельно и проверяется перед публикацией любого DTO; ошибки не раскрывают строки/cause. Защищённые тесты, assets, старые production-файлы и прочие документы не изменялись.

Координатор выполнил форматирование и все проверки; исправления после ошибок не потребовались. baseline-red.log подтверждает исходный compile-RED обеих целей; production-format.log содержит только пробельные изменения двух новых файлов. preview.log: BUILD SUCCESSFUL, JVM с --rerun — 32/32, ktlintCheck/detekt/lintGithubDebug — 0 ошибок и 21 предупреждение lint; оба APK собраны. Фактический targeted Android на API 30 с настоящим Rust: instrument-bridge.log — 7/7 новых контрактов, instrument-backup.log — 27/27 действующих backup-контрактов. Все журналы находятся в build/plinth-preview-check. Исполнитель сборки, форматтер и эмулятор не запускал. Перед локальным коммитом проверяются git diff --check и неизменность protected paths; коммит и push разрешены только в work/journal-saf-preview. Независимое итоговое Astra max ревью и разрешение слияния остаются отдельными этапами.

## Ревью

Допуск исходного решения: Astra max, journal-saf-preview-design-20270102.md.
Ревью этого плана, защиты и baseline: ожидается.
