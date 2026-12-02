# yu5f-row-key — отдельная идентичность строк поиска

> Файл задачи по `docs/work/TEMPLATE.md`; исполнитель production меняет только
> раздел «Отчёт исполнителя». Порядок работы — `docs/work/README.md`.
> Это реконструкция Windows от 2026-12-03: Linux-план и три теста от
> 2026-11-29 отсутствуют в Git и на этой машине. Их точный текст, метрики и
> результаты не восстановлены; этот файл не выдаётся за исходный артефакт.

- **Ветка:** `work/yu5f` · **Ворктри:** `C:\claude\Plinth-yu5f`.
- **Основа:** существующая `work/yu5f` на `6adc80e015802f6779757f1cb0b8aff9464648b0`.
- **Коммит тестов:** первый commit, добавляющий `Yu5fRowKeyScreenTest.kt`;
  полный hash координатор записывает в main/решениях после создания commit.
  Найти его: `git log --diff-filter=A -1 --format=%H -- app/src/androidTest/kotlin/io/github/puflik/plinth/ui/search/Yu5fRowKeyScreenTest.kt`.
- **Откуда:** R2 независимого ревью `yu5f-search-ui-review-20261128.md`
  (копия координатора: `C:\claude\Plinth\docs\work\yu5f-search-ui-review-20261128.md`,
  строки 38–44); принятый контракт `docs/work/yu5f.md`, разделы
  «Сдвиг после плеера» и «Инварианты».
- **Данные пользователя:** не меняются; только identity элементов Compose.
  Журнал, CRDT, миграции, каталог и storage/action key вне объёма.
- **Исследование и ревью:** по процессу `gpt-6-astra`, `xhigh`;
  новое независимое ревью реконструкции ещё не выполнено.
- **Планировщик:** роль `plinth_planner`, привязанная к `gpt-6.1-sol`, `xhigh`;
  это фактическое назначение запуска, непосредственный runtime ID не доступен.
- **Исполнитель:** следующий отдельный этап — `gpt-6.1-terra`, `high`,
  ограниченная правка UI после подтверждённого RED и приёмки плана.
- **План до реализации:** ожидает независимой приёмки координатором/Astra;
  если решение затронет хранение или действия, остановиться до Astra `max`.

## Цель

TRACK и ALBUM одного provider с одинаковым external должны независимо
отображаться до и после «Показать все», без повторяющихся LazyColumn keys.
Одинаковый external у разных provider также сохраняет независимые строки.

## Контекст

- `docs/work/yu5f.md`, строки 58–85: preview, key contract и инварианты.
- `SearchScreen.kt`: `tracks`, `section`, `SongItem`, `header`, ключи заголовков
  и служебных строк (номера могут сдвигаться).
- `OnlineSongs.kt:49–54`: `songKey(provider, result)` равен
  `"$provider/${result.external}"` и используется для `SearchUiState.songs`.
- `Yu5aSearchSongsScreenTest.kt`: прежние проверки действий TRACK/ALBUM.
- `Yu5fSearchSectionsScreenTest.kt`, `Yu5fPendingSectionScreenTest.kt`,
  `Yu5fQuerySwitchExpansionTest.kt`: прежние guards, без миграции или правок.

В собственном worktree граф отсутствует. Read-only `graphify query` в основном
клоне 2026-12-03 завершился `ModuleNotFoundError: graphify`; использована
ограниченная сверка исходников. Пересборка/обновление графа не запускались.

## Решение

Ввести отдельную стабильную identity UI в `SearchScreen.kt` и применять её
только в LazyColumn. Online row identity включает namespace online, provider,
external и kind; library row identity включает отдельный namespace library и
track ID. Замена kind при прежних provider/external создаёт новую identity.
Ключи не зависят от позиции, title, preview/expanded, busy или liked.
Представление ключа должно однозначно различать компоненты и поддерживать
Compose save/restore; нельзя полагаться на случайное отсутствие разделителей
во внешнем идентификаторе. Не вводить новый публичный API ради этой правки.

Сохранить существующие provider-prefixed ключи заголовков, loading, problem,
empty и Show all; library/online row namespace с ними не пересекаются.
На обновлении ответа не использовать случайные keys и не пересоздавать весь
список. Библиотечная строка должна получать одинаковую identity и в отдельном
списке, и внутри общей выдачи. Exact duplicate одного provider/external/kind
не является новым контрактом дедупликации в этой задаче.

`songKey`, `OnlineSongs`, `SearchUiState.songs`, resolve/add/cache/busy/liked,
TrackActions и передаваемые в callback provider/external/kind не менять.
UI identity не является новым storage key; изменение строкового формата
`songKey` ради устранения коллизии запрещено.

## Инварианты

- TRACK и ALBUM одного provider/external имеют разные UI keys.
- Разные provider с одинаковым external/kind имеют разные UI keys.
- Library, online и служебные строки имеют разные namespaces.
- Ключ той же сущности стабилен при preview/expanded и обновлении ответа;
  смена kind меняет UI identity.
- «Показать все» раскрывает локальный полный ответ без нового search,
  resolve/add, проигрывания или открытия альбома.
- TRACK остаётся песней с прежними действиями, ALBUM открывает прежний header.
- Storage/action key `songKey` остаётся побайтно прежним по смыслу и формату;
  исходные guards не меняются, не удаляются, не игнорируются и не ослабляются.

## Файлы

**Менять на текущем этапе реконструкции:**

- `docs/work/yu5f-row-key.md` — задача и текущие результаты планировщика.
- `app/src/androidTest/kotlin/io/github/puflik/plinth/ui/search/Yu5fRowKeyScreenTest.kt`
  — отдельные три regression scenarios через настоящий SearchScreen и VM.

**Менять будущему исполнителю только после приёмки RED/плана:**

- `app/src/main/kotlin/io/github/puflik/plinth/ui/search/SearchScreen.kt`
  — только UI row identity и необходимые локальные приватные helpers.
- `docs/work/yu5f-row-key.md` — только «Отчёт исполнителя».

**Защищённые тесты:** новый `Yu5fRowKeyScreenTest.kt` из опорного commit;
все прежние защищённые тесты/fixtures из `docs/work/yu5f.md` и иных задач
сохраняют защиту, включая `Yu5fQuerySwitchExpansionTest.kt` и
`Yu5fPendingSectionScreenTest.kt`. Ни один из них не входит в список правок.

**Не трогать:** всё прочее; явно `OnlineSongs.kt`, `SearchViewModel.kt`,
sharedTest fixtures, core, repositories, `MainActivity`, `PlinthNavHost`,
ресурсы, зависимости, настройки сборки, `AGENTS.md`, `tasks*.md`,
`CHANGELOG.md`, `docs/decisions.md`, `docs/work/yu5f.md`, план.

## Тесты (отдельный защищённый файл)

1. Один provider возвращает TRACK и ALBUM с одинаковым external в первых
   двух строках. Обе строки доступны через настоящий список; ALBUM открывает
   точный прежний header, без resolve/add или открытия плеера.
   На исходном коде ожидается duplicate LazyColumn key при показе пары.
2. У одного provider TRACK стоит пятым, ALBUM с тем же external — шестым.
   Пятая строка и «Показать все» доступны; шестая отсутствует до раскрытия.
   Нажатие настоящей кнопки делает шестую строку доступной и сохраняет TRACK,
   без повторного поиска и действий. На исходном коде ожидается duplicate
   key после раскрытия и измерения обеих строк.
3. Положительный контроль: одинаковый external/kind у Internet Archive и
   YouTube. Обе строки видимы/достижимы, каждая открывает header своего
   provider. На исходном коде этот контроль должен проходить: provider уже
   является частью старого ключа. Это не третий ожидаемый RED.

Тесты не проверяют строковый helper вместо UI и не ловят/проглатывают
duplicate-key exception. Полный поиск LazyColumn позволяет отличить отсутствие
шестой строки от виртуализации. Состояние VM ожидается до проверок UI, без
фиксированных sleep. Смена kind при обновлении, library namespace и
неизменность storage key отдельно проверяются независимым просмотром diff;
три сценария не выдаются за runtime покрытие этих дополнительных инвариантов.

## Проверки

Gradle/AVD выполняет координатор; планировщик их параллельно не запускает.
JAVA_HOME/SDK — по `docs/work/README.md`; использовать только выбранный AVD.

```powershell
git diff --check
.\gradlew.bat :app:ktlintCheck :app:detekt :app:compileGithubDebugAndroidTestKotlin
$env:ANDROID_SERIAL = 'emulator-5580'
.\gradlew.bat :app:connectedGithubDebugAndroidTest --rerun '-Pandroid.testInstrumentationRunnerArguments.class=io.github.puflik.plinth.ui.search.Yu5fRowKeyScreenTest'
```

`emulator-5580` — фактически выбранный AVD этого baseline;
ANDROID_SERIAL и запуск Gradle должны быть в одном shell-вызове. Для
production correction затем нужны прежние search guards и unit/lint по
`docs/work/yu5f.md`, а также точное сравнение protected tests с опорным commit.
Логи, число executed tests и причина RED сохраняются координатором в отчёте;
сборка APK, compile и FROM-CACHE не считаются выполнением instrumentation.

## Готово, когда

- Задача и три теста восстановлены отдельными файлами, реконструкция помечена.
- До production подтверждён runtime RED двух cross-kind сценариев на исходном
  коде; положительный provider-control исполняется и проходит.
- После отдельной реализации все три runtime scenarios и прежние guards
  проходят, protected diff пуст и независимое ревью подтверждает инварианты.
- Наличие этих tests не закрывает R3, навигацию/scroll или всю Ю5f.

## Остановиться и написать, если

- Требуется менять protected tests, общие fixtures или файлы вне списка.
- Нужны изменения storage/action key либо данных: требуется Astra `max` до кода.
- Две проверки подряд падают из-за test/setup после одной коррекции.
- Runtime не выполнен: не объявлять RED/GREEN по чтению кода или компиляции.

## Отчёт планировщика — реконструкция 2026-12-03

- Фактическое назначение: `plinth_planner` = `gpt-6.1-sol`, `xhigh`
  (подтверждено координатором; непосредственный ID runtime не виден).
- Лимиты перед запуском переданы координатором: 22%/7%.
- Проверена чистая `work/yu5f` на `6adc80e`; два исходных Linux-файла отсутствуют.
- Сначала сохранена эта задача, затем создан отдельный `Yu5fRowKeyScreenTest.kt`
  с тремя `@Test`: preview collision, collision после раскрытия и
  положительный different-provider control. Оригинальные guards не менялись.
- Статически подтверждены `tracks -> track.id.value` и
  `section -> songKey(provider, result)`, где kind отсутствует.
- Проверка whitespace обоих новых файлов через `git diff --no-index --check`
  с `NUL` прошла; tracked diff от `6adc80e` пуст, новых файлов ровно два.
- Координатор запустил compile/ktlint/detekt; результаты ещё не получены.
  Планировщик Gradle/AVD не запускал. Подтверждённого runtime RED на этой
  реконструкции пока нет; commit/push ожидают проверки.
- Первый запуск Gradle координатор прервал из-за одновременного Hilt,
  не из-за нового теста; результаты compile/runtime этим не подтверждены.
  До последовательного перезапуска согласована коррекция второго fixture:
  TRACK/ALBUM стоят рядом на позициях 5/6, чтобы воспроизведение коллизии
  не зависело от одновременной видимости первой и шестой строк.
- Координатор подтвердил успешную Kotlin compilation второго текста теста.
  Единственное замечание ktlint — `standard:condition-wrapping` в строке 150:
  три операнда одного условия перенесены на отдельные строки без изменения
  смысла. Одна коррекция по результату проверки использована; повторный
  ktlint/detekt/compile и runtime текущего форматирования пока ожидаются.
- После коррекции координатор сообщил PASS `ktlintCheck`,
  `assembleGithubDebug` и `assembleGithubDebugAndroidTest` на итоговом тексте.
  Detekt ещё получает зависимости; начаты три отдельных запуска
  instrumentation, результаты ожидаются. Сборка обоих APK не объявляется
  выполнением UI scenarios.

### Подтверждённый runtime baseline — 2026-12-03

Координатор выполнил три отдельных запуска по одному методу на AVD
`Plinth_R2_API36`, Android API 36 x86_64, serial `emulator-5580`, обычный
ADB server port `5037`. Планировщик сверил результаты и число выполненных
тестов в `C:\claude\plinth-r2-avds\baseline.log`; это новые факты Windows,
не восстановленная история Linux.

| Сценарий | Фактический результат | Время runner |
|---|---|---|
| Preview TRACK/ALBUM одного provider/external | RED: 1 test, 1 failure | 3.561 s |
| TRACK пятый, ALBUM шестой, затем «Показать все» | RED: 1 test, 1 failure | 3.877 s |
| Одинаковый external/kind разных provider | PASS: OK (1 test) | 5.797 s |

Оба RED вызваны `IllegalArgumentException: Key "archive.org/shared-external"
was already used`, из измерения LazyColumn/SubcomposeLayout. Compilation
успешна; это ожидаемый дефект UI identity, а не setup failure. Контроль разных
provider действительно выполнен. В тесте раскрытия предварительные проверки
пятой строки, скрытой шестой и кнопки пройдены до duplicate-key exception.

Проверяемая production-основа остаётся `6adc80e`; production/старые guards не
изменялись. SHA256 файла нового теста:
`a7d214c06ca7b6c84f9fac13a2d752b242ad2141eecf86737ec7f05c8446fb67`.
Координатор сверил установленные на AVD APK с собранными файлами:

- app APK: `83fc4dd3c2907ae98f15d1d09d18afa2f560b2bd66cf2f6114b0076d1e57e97d`;
- test APK: `b24a88f010616a918704b39f26f009e676c695ca67de24b15b8c9a55700b0016`.

Эквивалентные отдельные runner-команды для установленной пары APK:

```powershell
$adbR2 = Join-Path $env:ANDROID_HOME 'platform-tools/adb.exe'
$classR2 = 'io.github.puflik.plinth.ui.search.Yu5fRowKeyScreenTest'
$runnerR2 = 'io.github.puflik.plinth.debug.test/androidx.test.runner.AndroidJUnitRunner'
& $adbR2 -P 5037 -s emulator-5580 shell am instrument -w -e class "${classR2}#the_same_external_and_kind_from_different_providers_keep_their_own_album_actions" $runnerR2
& $adbR2 -P 5037 -s emulator-5580 shell am instrument -w -e class "${classR2}#track_and_album_with_the_same_external_are_both_available_in_the_preview" $runnerR2
& $adbR2 -P 5037 -s emulator-5580 shell am instrument -w -e class "${classR2}#show_all_keeps_the_fifth_track_and_sixth_album_with_the_same_external" $runnerR2
```

Итог реконструкции: два валидных runtime RED и положительный control PASS;
`ktlintCheck` и обе APK-сборки PASS. Detekt также PASS (1m36s), протокол
`C:\claude\plinth-r2-detekt.log`; загрузка зависимостей завершилась успешно.
Координатор остановил AVD и подтвердил освобождение его портов.
По явному указанию координатора задача и тест фиксируются одним опорным
commit и обычным прямым push в `work/yu5f`; полный hash и публикацию результатов
в main/решениях выполняет координатор. Production correction не начиналась.

## Отчёт исполнителя

_Production не реализован. Будущий исполнитель пишет фактические model/effort,
commit, проверки, runtime результаты, ограничения и вопросы только здесь._

## Ревью

_Независимое ревью реконструкции ожидается. Сверить весь контракт R2, отдельную
UI identity, protected diff, неизменность storage/action key и фактический runtime._
