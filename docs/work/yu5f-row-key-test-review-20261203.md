# R2: независимая проверка тестов и плана — 2026-12-03

Проверяемый commit: `f06930a8e6b6c0af26a99a7f9bb32c1c5c0cedd5`,
base `6adc80e015802f6779757f1cb0b8aff9464648b0`, `work/yu5f`.
Фактическое назначение: `plinth_researcher`, `gpt-6-astra`, effort `xhigh`;
независимый runtime model ID инструментами не раскрывается.
Ревью ограничено R2 до production; без Gradle/AVD, дополнительных агентов,
изменений исходников, коммитов и публикации. Единственная запись — этот файл.

## Ход проверки

- Прочитаны AGENTS.md, рабочий процесс, роли, точка продолжения и задача R2.
- Проверяемый worktree чистый, HEAD совпадает с указанным commit.
- `git diff --name-status 6adc80e f06930a` содержит только новые
  `Yu5fRowKeyScreenTest.kt` и `docs/work/yu5f-row-key.md`:
  production и прежние tracked guards не изменялись в этом диапазоне.
- План явно отделяет UI identity от `songKey`, запрещает изменения хранения
  и действий, ограничивает реализацию `SearchScreen.kt`; R3 вне объёма.
- Read-only `graphify query` в основном worktree завершился
  `ModuleNotFoundError: graphify`; NetworkX также отсутствует. Выполнены
  ограниченный поиск JSON и BFS средствами стандартной библиотеки Python
  от SearchViewModel (18 узлов, включая SearchScreen), факты сверены с кодом.
  Граф не обновлялся и не подтверждает свежесть реконструированных тестов.

## Проверенные доказательства

- Новый тест создаёт настоящий `SearchViewModel` и `SearchScreen`, вводит
  запрос через UI, ждёт полный `OnlineResults.Found` и ищет строки через
  LazyColumn (`Yu5fRowKeyScreenTest.kt:122–164`); репозитории и audio fake.
  Helper ключа не подменяется. Три сценария — три обычных `@Test`.
- `baseline.log:14–36`: different-provider контроль выполнен, `OK (1 test)`,
  5.797 s. Preview: `:37–287`, 1 test / 1 failure, 3.561 s.
  После раскрытия: `:288–541`, 1 test / 1 failure, 3.877 s.
  Оба RED имеют `IllegalArgumentException: Key "archive.org/shared-external"
  was already used` из LazyColumn/SubcomposeLayout; это не timeout/setup.
- SHA-256 сырого `baseline.log` независимо пересчитан:
  `07b34056c249a1c542d95e8b8ec61ef87d07b2aa38ab681b8518b12b2f667e7a`;
  совпадает с `yu5f-row-key-red-20261203.md`. Начало лога содержит совпадающие
  host/device SHA-256 обоих APK и успешные установки.
- В expand fixture TRACK пятый, ALBUM шестой; до click выполняются поиск
  пятой строки, полный безуспешный поиск шестой, проверка кнопки и счётчиков
  (`Yu5fRowKeyScreenTest.kt:76–92`). До раскрытия production использует
  `take(5)`, после — полный ответ (`SearchScreen.kt:220–221`). Отнесение RED
  к раскрытию опирается на этот control flow и исходники; отдельной метки
  этапа или test-thread строки в асинхронном stack baseline нет.
- `SearchScreen.kt:174,221` подтверждает оба места UI keys; один `tracks`
  helper обслуживает библиотеку в обеих ветках. `:280` читает song state через
  старый `songKey`; `SearchViewModel.kt:205–206` использует его для TRACK busy
  guard. `OnlineSongs.kt:50–54` задаёт `provider/external`: это отдельный
  контракт действий/кэша, менять его для решения R2 нельзя.

## Вердикт: PASS для плана и защищённого baseline R2

Блокирующих замечаний к `f06930a` нет. Подтверждённый RED пригоден для
следующего ограниченного production этапа. Это не GREEN исправления,
не приёмка всей Ю5f и не разрешение на слияние или релиз.

Решение достаточно определено: отдельные namespaces library/online,
для library стабильный TrackId в обеих формах списка, для online полный
кортеж provider/external/kind, однозначное кодирование компонентов и
saveable представление. Позиция, title, preview/expanded, busy/liked не входят
в identity. Служебные keys сохраняются. Exact duplicates одного кортежа
намеренно не получают нового контракта дедупликации.

Вызовов CRDT, миграций, relinking или recovery в принятом решении нет;
для этого UI-only объёма data reviewer не требуется. Расширение решения на
storage/action key требует отдельного `plinth_data_reviewer` (`Astra max`)
до кода, как уже предписано задачей.

## Ограничения guards и приёмки

- Новые тесты подтверждают доступность TRACK/ALBUM и правильный header
  альбома; после expand проверяют отсутствие самопроизвольного открытия.
  Счётчики контролируют ровно один search каждого provider, отсутствие
  album-resolve/add, открытия плеера и audio preparation. TRACK click, меню,
  liked/busy/cache уже защищены прежними guards; новые тесты их не заменяют.
  Связь счётчика `resolves` с действием проверена: `OnlineSongs.kt:106–113`
  разрешает песню именно через `online.album`, затем `online.add`.
- Проверка скрытой шестой строки ожидает общий `AssertionError` от полного
  scroll поиска, без проверки текста ошибки. Это ограничение диагностики;
  `IllegalArgumentException` duplicate-key она не поглощает. Соседние
  проверки существования пятой строки и кнопки ограничивают ложные причины.
- Три scenarios не доказывают library namespace, отсутствие коллизий при
  разделителях во внешнем ID, смену kind на обновлении и стабильность ключа
  при reorder/preview/expanded. Эти инварианты обязательны при независимом
  просмотре production diff. Нет прямой проверки save/restore ключа,
  реального NavHost, scroll или мини-плеера: R3 остаётся вне этого вердикта.
- Сохранённые APK и новый test file независимо хешированы: все три SHA-256
  совпали с протоколом/задачей. Просмотрен runner script с тремя отдельными
  методами и привязкой к `Plinth_R2_API36`/`emulator-5580`. Ревью не
  перезапускало instrumentation, Gradle, старые guards или both-flavor CI;
  сообщения о build/style PASS взяты из протокола координатора.

## Следующий шаг

Назначить один `plinth_ui_executor` (`gpt-6.1-terra`, `high`) по принятой
задаче: менять только keys/private helpers в `SearchScreen.kt` и раздел
«Отчёт исполнителя» `yu5f-row-key.md`. Защищённая опора — полный `f06930a`;
новый тест и все прежние guards/fixtures сохраняются без изменений.
После реализации выполнить три новых scenarios и прежние search guards,
предписанные unit/style/lint/CI проверки; зафиксировать реальные результаты,
сверить protected diff и передать production diff независимому ревью.
Будущий GREEN этим отчётом не предсказывается.

Финальная проверка: `git diff --check 6adc80e f06930a` PASS;
production/unit/shared trees неизменны, androidTest diff содержит только
новый файл, tracked worktree чистый. Изменён только этот review artifact;
чужие изменения main сохранены, commit/push оставлены координатору.
