# journal-saf-cursor — полный EOF Android cursor

> Файл задачи для исполнителя; менять только «Отчёт исполнителя».
> Порядок: `docs/work/README.md`.

- **Ветка:** `work/journal-saf-cursor` · **Ворктри:** `C:\claude\Plinth-journal-saf-cursor`.
- **Основа:** `78cb47c7c21deef5b7ad364d01fb9d64cf6f5048` · **Коммит тестов:** `035adb84ef582d94a11008ab7ac0042b42a771e9` (первый в ветке).
- **Откуда:** B1, `C:\claude\Plinth\docs\work\journal-saf-post-20270101.md`, разделы «Контракт ограниченной коррекции B1» и «Необходимая защита коррекции» (Astra max).
- **Данные пользователя:** да, полнота read-only снимка журнала SAF.
- **Исследование и ревью:** `gpt-6-astra`, `max`.
- **Планировщик, фактически:** `gpt-6.1-sol`, `xhigh`.
- **Исполнитель:** `gpt-6.1-sol`, `high`; ограниченная коррекция утверждённого адаптера.
- **План до реализации:** ожидает независимое Astra max ревью этого плана и защиты; до допуска код не начинать.

## Цель

`SafListing.next()` признаёт EOF только после доказанного полного обхода cursor.
Преждевременный false, некорректные count/позиции и ошибки доступа дают Failure без снимка.

## Контекст

Читать `AGENTS.md`, `docs/work/README.md`, `docs/work/AGENT_ROLES.md`;
`SafPlnmCapture.kt` (SafReadPort, SafListing), `StrictPlnmCapture.kt`
(inventory/list, budget), `PlnmCapture.kt` (ошибки), новый защищённый тест ниже.
Граф проверен координатором и отстаёт; фактическая основа — исходники указанного SHA.
Старый Android `Fault.MOVE` бросает исключение и не проверяет обычный false.

## Решение

Применить контракт B1 Astra без нового API, зависимостей или изменения StrictPlnmCapture:

1. Для каждой описи сохранить собственный начальный неотрицательный count и число выданных строк; начальная позиция строго -1. Дальнейшие успешные позиции строго 0..count-1 без пропуска/повтора.
2. Возвращать null лишь после count выданных строк, false при следующем движении, конечной позиции count и неизменного count. Для настоящего пустого cursor count=0 нужен обычный переход за конец; одного isAfterLast недостаточно.
3. Преждевременный false — Unavailable; изменение count при обходе/EOF — ChangedDuringRead; отрицательный count, неправильная начальная/текущая/конечная позиция и противоречивое true — IncompleteSource; исключения count/position/move — Unavailable. Категории проверяются отдельными неисправностями без приоритета независимых одновременных ошибок.
4. Снимать и сверять count/позиции в текущем проходе, включая EOF. Проверки обязательных колонок, ранних/поздних extras и close сохранить.
5. Любые новые обращения к cursor делать после регистрации ресурса в track и под cleanup; eager getCount в конструкторе SafListing до track без собственного закрытия запрещён.
6. Дополнительное состояние только скалярное, без переполнения; никакого allocation по count, предварительного обхода, повторов или новых L0/L1/L2. Прежние бюджеты проверяются до роста коллекций.

## Инварианты

Capture/recheck только читают; snapshot, sourceId, Core и форматы неизменны.
Failure и отмена не возвращают префикс/пустой Success, не меняют expected.
Все cursor/stream закрываются, включая раннюю ошибку проверки, отмену и поздние ресурсы.
Отменённый Job сохраняет CancellationException; нет повторных попыток чтения.
Успех сохраняет три полные описи и два чтения файлов; порядок строк несущественен.

## Файлы

- **Менять исполнителю:** `app/src/main/kotlin/io/github/puflik/plinth/backup/SafPlnmCapture.kt`; только раздел «Отчёт исполнителя» этого задания.
- **Не трогать:** всё остальное, в том числе StrictPlnmCapture, Core, зависимости, manifest, UI, старую защиту `48ea309`, CHANGELOG, tasks, decisions, AGENTS.
- **Защищённые тесты** (исполнителю не менять, не удалять, не глушить):
  - новый `app/src/androidTest/kotlin/io/github/puflik/plinth/backup/SafPlnmCursorTest.kt` — опорный SHA `035adb84ef582d94a11008ab7ac0042b42a771e9`;
  - прежняя защита `48ea309`: `app/src/androidTest/kotlin/io/github/puflik/plinth/backup/SafPlnmCaptureContractTest.kt`, `app/src/test/kotlin/io/github/puflik/plinth/backup/PlnmCaptureContractTest.kt`, `app/src/test/kotlin/io/github/puflik/plinth/backup/PlnmCaptureBoundaryTest.kt`.

## Тесты (написаны в коммите тестов)

Новый JUnit4 SafPlnmCursorTest использует реальный MatrixCursor.onMove=false,
CursorWrapper, ContentResolver.wrap и InstrumentationRegistry на API30+.
Нет новых зависимостей или правок прежних тестов.

- Journal: повторяемый false каждого нового cursor на первой/второй строке L0 → Unavailable, закрытие, ноль открытий файлов.
- Root/.plinth: false до цели/после найденной цели → Unavailable, не MissingJournal/успех.
- Полная L0, false только L1/L2 → отказ всего capture, закрытие ранее открытых файлов.
- Recheck: false, затем исправный источник → Failure, затем Match исходному expected; IDs/bytes/sourceId неизменны.
- Count уменьшается/увеличивается после строки/на EOF → ChangedDuringRead.
- Отрицательный count, неверная начальная позиция, пропуск/повтор позиции при true, неверный EOF/противоречивое true на EOF → IncompleteSource.
- Count/position бросают до первой строки/на EOF → Unavailable и закрытый созданный cursor.
- Реально пустой journal/полные строки с меняющимся порядком → Success, три полные описи.
- Лимит файлов/строк на большом journal → LimitExceeded после второй строки, без предварительного обхода/открытия файлов.

Старый код доверяет одному moveToNext=false и не читает count/position: новые
проверки падают утверждениями, а не компиляцией. Координатор подтвердил точный
RED опоры 035adb8 на API30: run=16, failures=7, skipped=0; все семь сбоев
относятся к новому классу, прежние семь сценариев зелёные. Планировщик сборки
не запускал по явному распределению.

## Проверки

PowerShell, JDK/SDK — `docs/work/README.md`; ANDROID_SERIAL обязательно указывает AVD.

```text
.\gradlew.bat :app:compileGithubDebugAndroidTestKotlin
.\gradlew.bat :app:connectedGithubDebugAndroidTest --rerun -Pandroid.testInstrumentationRunnerArguments.class=io.github.puflik.plinth.backup.SafPlnmCursorTest
.\gradlew.bat testGithubDebugUnitTest --rerun ktlintCheck detekt lintGithubDebug
.\gradlew.bat :app:connectedGithubDebugAndroidTest --rerun -Pandroid.testInstrumentationRunnerArguments.package=io.github.puflik.plinth.backup
```

Фиксировать свежие результаты отдельно от cache и компиляции APK.
Координатор проверяет diff защиты от нового SHA и от `48ea309`.
Rust/релизы/интеграцию восстановления не запускать; отдельный запрет M110 сохраняется.

## Готово, когда

Все новые и прежние компонентные проверки зелёные; исходный RED подтверждён.
Защита не изменена, production diff ограничен SafPlnmCapture.kt.
Astra max проверила план до кода и точный результат после кода.
Координатор выполняет публикации; планировщик создаёт только локальные коммиты.

## Остановиться и написать, если

- Сомнение в контракте или защищённом тесте; требуется иной файл/API.
- Проверка упала повторно после одной коррекции: стоп, отчёт, коммит.
- Нет независимого допуска Astra max перед реализацией.

## Отчёт планировщика

Фактически `gpt-6.1-sol`, `xhigh`; прочитаны правила, шаблон, контракт B1,
адаптер и прежний Android-стенд. Подготовлена отдельная защита полной матрицы;
production и прежние тесты не изменены. Первый локальный коммит защиты:
035adb84ef582d94a11008ab7ac0042b42a771e9. Координатор выполнил свежую
компиляцию и реальный API30 прогон через Windows probe-build.ps1 для точного
035adb8: 7 прежних + 9 новых, run=16 failures=7 skipped=0. Все семь
assertion-failures в SafPlnmCursorTest, включая ложный Success; прежние семь
зелёные. Лог: build/plinth-saf-check-20270101/runtime-final-red.log.
Это результат координатора, не самостоятельный прогон планировщика.
ktlint/detekt/lint, CI и независимый допуск Astra max остаются следующему этапу.
Лимиты перед запуском по сообщению координатора: 60% / 19%; агентов не запускал.

Отдельная коррекция защиты по назначению координатора: фактически
`gpt-6.1-sol`, `xhigh`; лимиты перед запуском по его сообщению 3% / 25%.
Исходная опора защиты — `035adb84ef582d94a11008ab7ac0042b42a771e9`;
исходный HEAD — `e3dd760749d29a40dc114351aae06f4291ed4516`.
Лог `build/plinth-saf-check-20270101/style-e3dd760.log` подтверждает исходный
FAIL ktlint в строках 325, 326, 370 и detekt getCount: сложность 15 при пороге 14.
Исправлены только переносы и выделен isInitialCountFailure: сравнение fault
остаётся первым, moves читается лишь при совпадении; позиция throw и порядок
последующих проверок неизменны. Утверждения и матрица неисправностей сохранены.
Локальный коммит коррекции теста и новая опора этого файла:
`28450325e05a0c05a206143c0a764a8ea7f75868`; исходная опора `035adb8`
сохранена выше для сравнения. Свежий git diff --check: PASS; точный diff
затрагивает только новый тест и «Отчёт планировщика».
Production и прежняя защита не изменялись. Сборки, тестовые прогоны, push,
агенты и релизы не запускались: свежие проверки выполняет координатор.

## Отчёт исполнителя

Фактически `gpt-6.1-sol`, `high`; реализация B1 на исходной опоре `12d505c`.
Допуск Astra max: `C:\claude\Plinth\docs\work\journal-saf-cursor-pre-20270101.md`.
Прочитаны обязательные правила, задача, допуск, адаптер, cleanup/бюджеты
StrictPlnmCapture, категории ошибок и новая защищённая матрица.

В SafListing добавлены только два скалярных счётчика; начальный count читается
лениво при next(), после track и под use. Перед/после каждого движения сверяются
неотрицательный неизменный count и последовательные позиции; null разрешён
только после выдачи всех строк и обычного false в позиции count, включая пустой
cursor. Ранний false даёт Unavailable, изменение count — ChangedDuringRead,
неверные count/позиции/true — IncompleteSource; исключения и отмена обрабатываются
прежним StrictPlnmCapture. Инкремент ограничен count, переполнения нет.
Колонки/extras/close, бюджеты и число проходов сохранены; выделений по count нет.

Меняются только SafPlnmCapture.kt и этот раздел; защищённые тесты не изменены.
Свежий git diff --check: PASS; локальный коммит реализации — этот коммит.
По явному распределению координатор выполняет все сборки, JVM/Android/статические
проверки, независимое ревью и push после локального коммита; здесь они не запускались.
Исходный RED принят из задачи, повторный запуск не выполнялся. Коррекций после
падений пока нет; агентов, релизов, merge/rebase и push не выполнялось.

## Ревью

_Независимо Astra max: допуск плана до кода; затем точный diff, неизменность
защиты, CI, полнота cursor, cleanup, отмена и бюджеты._
