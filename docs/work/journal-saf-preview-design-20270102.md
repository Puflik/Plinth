# Допуск SAF → Rust preview: ревью до плана

- Дата: 2027-01-02; модель/effort: `gpt-6-astra` / `max` (`plinth_data_reviewer`).
- Назначение: независимое ревью сохранности данных; без реализации, сборок, коммитов и дополнительных агентов.
- Проверенная база: `C:\claude\Plinth-journal-backup-path`, ветка `work/journal-backup-path`, HEAD `a6bdd55c92a059dedee4444f1f256f03d22711b0`; рабочее дерево чистое. Это не `main`.
- Область: изолированный read-only мост пакета `ffi` от целого `CapturedPlnmSet` к `PlnmInput` и `PlnmPreview`, совместная повторная сверка SAF/Rust, результат, закрытие/отмена. `Core::open`, adopt, UI/DI, M110/E49 исключены.
- Окна 2% / 42% проверены координатором перед запуском. Граф устарел; фактический код имеет приоритет.

## Ход ревью

- Прочитан `AGENTS.md`; подтверждены роль, фактический HEAD и отсутствие локальных изменений базы.
- Файл задачи ещё не создан: этот документ задаёт допуск для последующего плана Sol; план и финальный diff потребуют отдельного ревью.
- Прочитаны README/AGENT_ROLES, ограниченные разделы CODEX и три назначенных прежних ревью. `graphify query` в основном checkout не работает: `ModuleNotFoundError: No module named 'graphify'`; обновления графа не было.
- Фактический `CapturedPlnmSet` владеет данными и предоставляет `internal compare(CaptureResult)`; доступность `internal` внутри Android-модуля позволяет мосту `ffi` повторно использовать SAF-сравнение без изменения слоя `backup`.
- `PlnmCapture.recheck` возвращает только Match/Changed/Failure, теряя новый снимок. Нельзя соединять его Match с Rust recheck исходных bytes: это разные доказательства. Нужен один новый `capture(expected.tree, expected.limits)`, его snapshot одновременно для `expected.compare(...)` и Rust `recheck`.
- Rust API на базе сохраняет input/limits, строго проверяет весь текущий набор до сравнения bytes, не открывает source/Core и не пишет. Document IDs отсутствуют в `PlnmInput`: Rust-true сам по себе недостаточен при смене ID файла.
- Пустые diff подтвердили сохранение `plnm_preview.rs`/его защиты от `a616569`, трёх production-файлов capture и cursor-защиты от `e6ebb4b`. Между `e6ebb4b` и `a6bdd55` изменены только прежний Android-стенд backup и его задача; его отдельное ревью здесь не заменяется.
- Проверен локальный generated Kotlin: `PlnmPreview` реализует `AutoCloseable`, имеет наблюдаемый `uniffiIsDestroyed`; input содержит `ByteArray`, limits/counts — `ULong`, millis — `Long`. Generated-файл изучен как свидетельство API, не редактировался; его соответствие свежей сборке должен подтвердить Android-прогон.

## Вердикт

**Допустить подготовку изолированного плана и защиты Sol xhigh от `a6bdd55`, с контрактом ниже.** Блокирующей зависимости от исправления M110/E49 для этого чистого компонента не найдено. После подготовки плана/RED требуется отдельный допуск Astra max до production-кода; после кода — независимое ревью. Ни этот документ, ни успешный preview не разрешают слияние всей цепочки восстановления, `Core::open`, adopt, запись или активацию источника.

## Минимальный API и владение

Production остаётся только в пакете `io.github.puflik.plinth.ffi`. Предлагаемые имена и обязательные сигнатуры для плана:

| API | Контракт |
|---|---|
| `PlnmPreviewBridge(capture: PlnmCapture, worker: CoroutineDispatcher)` | Явные зависимости; без Hilt/DI/startup, Core и настроек |
| `suspend fun inspect(snapshot: CapturedPlnmSet): PlnmInspectResult` | Только уже целый снимок; не принимает список выбранных файлов, путь или отдельные preview-limits |
| `PlnmInspectResult.Ready(proposal: PlnmProposal)` / `.Failure(reason: PlnmPreviewFailure)` | Успех лишь после strict Rust и полного перевода summary |
| `PlnmProposal.summary(): PlnmPreviewSummary` | Собственные Kotlin DTO; независимые копии контейнеров при каждом экспорте |
| `suspend PlnmProposal.recheck(): PlnmProposalRecheck` | `Match`, `Changed`, `Failure(reason)`; всегда относительно исходного снимка |
| `PlnmPreviewFailure` | `Capture(CaptureError)`, `Native(CoreProblem)`, `Bridge` для неожиданного отказа моста; без текстов/cause/URI/bytes |

`PlnmPreviewSummary`: `files: List<PlnmPreviewFileSummary>`, `superseded: List<String>`; file summary сохраняет `name: String`, `writtenAtMillis: Long`, отдельные `likes/playlists/plays: ULong` и собственный enum трёх relations. Никакого суммирования копий, выбора победителя, изменения порядка Rust-summary или приведения unsigned counts к `Long`/`Int`. Native категории передаются точно через существующий чистый `CoreProblem`; Unsupported и ResourceLimit уже объединены Rust в Storage, различать их по строкам запрещено. `CancellationException` всегда выбрасывается отдельно.

**Выбранное упрощение: native handle живёт только внутри одного вызова.** `inspect` создаёт `PlnmPreview.inspect(...).use { ...summary... }` и закрывает объект до возврата собственного результата. Proposal хранит только исходный immutable `CapturedPlnmSet`, собственную summary и зависимости повторного чтения; публичный `close()` ему не нужен. При recheck новый локальный native preview создаётся из той же исходной опоры и limits, вызывает настоящий Rust `recheck(current)` и закрывается в том же worker-вызове. Это повторяет проверку исходного набора, но устраняет потерю native handle при отмене на возврате из `withContext`, гонку публичного close/recheck и долгоживущую вторую native-копию данных. Другую модель владения нельзя молча подменять в реализации — потребуется отдельное решение до кода.

Допустим маленький `internal` test seam фабрики native preview, с production-default строго `PlnmPreview.inspect`. Он нужен для наблюдения закрытия и детерминированных отказов/отмены; публичный API generated-типы не принимает и не возвращает. Это не подключение DI приложения. Реальные Android-тесты обязательно используют настоящую Rust-фабрику; подмена допустима лишь для отдельных JVM-проверок lifecycle/mapping.

## Полнота, повтор и ошибки

1. Mapper берёт **все** `snapshot.files()`: буквальный `sourceId`, каждое полное имя и все bytes. Никаких фильтров/выборки, basename/trim/нормализации, толерантного parser или предварительного декодирования Kotlin. Snapshot/его bytes не изменяются; исходный URI никогда не становится filesystem-path.
2. Четыре Rust-limits получаются только из `snapshot.limits` без сужения: `maxFiles`, `maxTotalBytes`, `maxTotalNameBytes`, `maxSourceIdBytes` → `ULong`. Ненулевые defaults не добавляются; нули остаются нулями. Остальные limits продолжают действовать в SAF capture. Русский/Unicode текст учитывается существующими UTF-8 budgets, а не `String.length`.
3. Recheck делает **ровно один** новый `capture(expected.tree, expected.limits)`. Failure возвращается как Capture-failure; нового native объекта тогда не нужно. Нельзя вызвать `capture.recheck(expected)`, затем отдельно читать файлы либо передать Rust исходные bytes.
4. При Success один и тот же новый snapshot поступает в `expected.compare(captureResult)` и в Rust `recheck`. `internal compare` доступен из `ffi` того же Android-модуля; менять `backup` ради публичного accessor не требуется. На реальном capture порядок канонизирован существующим `sortedBy`.
5. Всякая успешная новая SAF-опись проходит Rust strict, даже если SAF-сравнение уже Changed. Повреждение/unsupported/пустой набор дают Native-failure, а не Changed/Match. После успешной Rust-проверки Match допустим **только** при SAF Match и Rust true; иначе Changed. Так фиксируется приоритет ошибок без двусмысленности.
6. Changed/Failure/отмена не обновляют snapshot, limits или summary предложения. Следующий вызов заново читает источник; автоматических retry/cache/resume нет. Восстановление исходного набора снова может дать Match. Параллельные вызовы независимы, поскольку baseline immutable, а native/resources принадлежат отдельным попыткам.

## Закрытие, отмена и реальные риски

| Риск | Обязательное ограничение |
|---|---|
| Rust не видит отдельные SAF document IDs | Совместная проверка одного snapshot; ID-only замена обязана дать Changed |
| Случайно передан лишь выбранный файл | Mapper и защищённые тесты доказывают полный набор, включая `.tmp`/неизвестное имя/невыбранный файл |
| Неполная опись скрыта за успешным Rust | Только успешный строгий capture; никаких пустых fallback или перехвата Capture-failure в Match |
| Отмена/исключение после создания native | `.use`/`finally` закрывает native и при ошибке summary, mapping, recheck; внутри native-scope нет suspension point |
| Синхронный Rust завершается после отмены | Mapping, compare и Rust идут на переданном worker; `ensureActive` до/после тяжёлого вызова и перед успехом, включая обработчик ошибки; нет detached jobs или swallow cancellation |
| Prompt cancellation при возврате dispatcher | Native уже закрыт до возврата `withContext`; потеряться может лишь обычный Kotlin DTO |
| Большие наборы и повторное marshaling | Все исходные budgets сохранены, но Kotlin/JNA/Rust создают дополнительные копии; 256 MiB — предел payload, не RSS и не гарантия против allocator abort/OOM |
| Обрыв процесса/повтор | Нет постоянного состояния и записей; теряется только временная попытка. Повтор не меняет прежнюю опору |
| Совместимость | Rust/API/форматы/зависимости/старые компоненты неизменны; собственные Kotlin DTO сохраняют числовую ширину и relations |

Отмена не обещает прерывание уже начатого синхронного Rust или deadline для неисправного SAF-провайдера; после наблюдаемой отмены Ready/Match не публикуются. Совпадение трёх описей/двух чтений остаётся наблюдаемым совпадением, не атомарным snapshot, блокировкой источника или разрешением будущей записи. Нельзя обещать защиту от провайдера, скрывающего документы или возвращающего прежние bytes после промежуточного изменения. Это прежние границы, не новые блокеры компонента.

## Разрешённые файлы будущего плана

От корня выбранного worktree; окончательный план обязан перечислить точные пути:

- Production, новые: `app/src/main/kotlin/io/github/puflik/plinth/ffi/PlnmPreviewBridge.kt`, `.../ffi/PlnmPreviewModels.kt`. Lifecycle/mapping помещаются здесь; изменение старых `Core*`/capture-файлов не требуется.
- Задача: `docs/work/journal-saf-preview.md`; защищённые JVM: `app/src/test/kotlin/io/github/puflik/plinth/ffi/PlnmPreviewBridgeContractTest.kt`, `.../ffi/PlnmPreviewBridgeBoundaryTest.kt`.
- Защищённый Android: `app/src/androidTest/kotlin/io/github/puflik/plinth/ffi/SafPlnmPreviewContractTest.kt`; тестовый provider/helper предпочтительно внутри этого файла, не в старой SAF-защите.
- Защищённые PLNM fixtures: использовать подготовленные координатором synthetic-наборы для всех трёх отношений; точные пути в `app/src/androidTest/assets/plnm-preview/` либо отдельном `.../ffi/PlnmPreviewFixtures.kt`, происхождение и ожидаемые данные фиксируются в плане до RED. По сообщению координатора они готовы; содержимое и успешный прогон этим ревью не подтверждены. Имеющийся corpus `core/sync/tests/fixtures/journal/0.2.0/copy.journal` — возможный дополнительный образец, не обязательная новая зависимость.

Не менять production Rust, generated-файлы, зависимости/Gradle/manifest, существующие protected tests, UI/DI/startup/grants/writers, `Core::open`, adopt, CHANGELOG/tasks/decisions. Не создавать «правильные» копии через открытие Core в Android-тесте. Если fixtures непригодны strict-инспектору, не ослаблять проверку и не добавлять генератор/новую dependency молча: зафиксировать блокер плана.

## Минимальная защищаемая матрица

| Группа | Минимальное доказательство |
|---|---|
| Android, настоящий Rust | Локальный provider через настоящий `ContentResolver` → `SafPlnmCapture` → новый bridge → `PlnmPreview.inspect/summary/recheck`. Подготовленный полный набор покрывает три relations, `.tmp`/неизвестное расширение, невыбранную копию и marker; все входят в summary с точными counts/millis, перестановка описи даёт Match. Никаких Core/adopt для подготовки |
| Строгость набора | Валидная копия плюс повреждённая **другая** копия → Native-failure, полностью пустой capture → Native-failure; query/loading/read отказ → Capture-failure. Ни success-prefix, ни «данных нет» вместо ошибки. Провайдер подтверждает только режим `r`, отсутствие write/grant действий и закрытые ресурсы |
| Общая опора recheck | Один полный capture на попытку; замена только documentId при прежних bytes/name → Changed, удаление второго файла при сохранении первого → Changed, изменение bytes повреждением → Native-failure; возврат исходного набора → Match. Смена цепочки/sourceId также не Match. Защита ловит использование исходных bytes вместо нового snapshot |
| Владение и отмена | Native-factory observer делегирует настоящему Rust и видит `uniffiIsDestroyed` после inspect/recheck, успеха и native-отказа. Детерминированные JVM-сценарии: summary/mapping падает после создания объекта, отмена до вызова/при SAF-ожидании/после native возврата перед выдачей DTO; handle закрыт, CancellationException сохранён, Ready/Match не выдан. Не дублировать все уже защищённые cursor faults |
| Чистый mapper/API | Все имена/bytes/sourceId и четыре limits точны; никакого `toInt`/signed сужения. Все три relations, millis MIN/MAX, ULong MAX/counts, порядок superseded через контролируемый native seam. Мутация экспортированных bytes/списков/summary не меняет исходную опору; повтор Failure/Changed/отмены не подменяет её. Нулевые budgets и UTF-8 имена не обходятся |
| Граница | Новый страж запрещает Core/open/adopt/writer/grants/settings/UI/DI в новых production-файлах; generated/JNA остаются внутри `ffi`, публичные сигнатуры используют собственные типы. Старые FfiBoundary/PlnmCaptureBoundary и baselines неизменны |

Один только JVM fake или сборка test APK не подтверждают мост. Планировщик фиксирует точный новый baseline-коммит защищённых тестов и исходный RED; compile-RED допустим лишь по отсутствующему API из данного решения. Затем нужны targeted JVM/стражи, ktlint/detekt/lint и фактический targeted Android-прогон с упакованным Rust `.so` на явно выбранном эмуляторе API 30+ (`ANDROID_SERIAL`, не личный телефон). Обычный instrumentation запускает application и потому сам по себе не доказывает pre-Core startup; доказываются независимость компонента и его read-only поведение. M110/E49/общий CI фиксируются отдельно, не объявляются зелёными по этому набору.

## Завершение ревью

Ревью ограничено решением следующего этапа и неизменностью принятых зависимостей на указанной базе. Production-диффа нового моста ещё нет; его независимое финальное ревью не выполнено и не заменяется этим допуском. Сборки/тесты/коммиты/релизы не запускались, старые protected tests не изменялись, новый baseline здесь не создавался. При дополнении защиты на ревью плана потребуется обновить baseline до исполнителя. Изменён только данный отчёт; чужие локальные файлы не затронуты.
