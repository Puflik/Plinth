# Открытие библиотеки при расхождении копий

27 декабря 2026 года. Предложение Sol для независимой проверки Astra max. Координатор сверил 49 имён по исходникам [ветки с тестами](https://github.com/Puflik/Plinth/tree/65026f020429868490599e49609ef6d5d66510d1/core/ffi/src). Правки тестов и реализации пока не согласованы.

**Решение автора.** Если нельзя определить, какая копия актуальна, остановить открытие, объяснить причину и сохранить обе копии. [Предыдущее ревью](journal-input-review-20261227.md) описывает первый этап проверки под блокировкой до любых изменений файлов.

**Главный риск.** В предложении 37 прежних сценариев меняют результат открытия. Сюда попадает и штатный перенос на другой телефон. [Android сохраняет только журнал](../../app/src/main/res/xml/data_extraction_rules.xml#L13), поэтому отсутствие базы и идентификатора на новом устройстве само по себе не доказывает конфликт. Сценарий переноса требует отдельного решения при ревью. Пока нет безопасного пути восстановить такую библиотеку, запрещать её открытие в выпускаемой версии нельзя.

## Как читать таблицы

- **Оставить** означает сохранить прежнее поведение в 12 сценариях, включая точные ошибки блокировки и неподдерживаемого формата.
- **Остановить** означает предложенную замену прежнего успешного открытия. Две попытки на одном входе должны вернуть `CoreError::Unavailable` с текстом «Невозможно определить актуальные данные библиотеки. Доступные исходные файлы сохранены.» После каждой попытки сверить пути, каталоги и байты всех файлов, кроме файла блокировки. Включить базу, WAL, SHM, журнал, идентификатор и служебные файлы.
- Независимые проверки импорта, повторной привязки и отметки восстановления проводить на отдельно подготовленной исправной библиотеке. Сохранить все предметные утверждения и проверить повтор операции. Успешный импорт на таком примере сам по себе не доказывает доступность восстановления при отказе запуска.
- Помимо этих 49 сценариев, все [12 новых тестов](https://github.com/Puflik/Plinth/blob/b91a1a80d6fe37ff834dd1aec26318769dfd0c6c/core/ffi/src/journal_input_tests.rs), их подготовка данных и подключения остаются неизменными.

Ссылки открывают исходные проверки на `65026f0`. В таблицах показано предлагаемое поведение при открытии и то, что дополнительно нужно защитить.

### `core/ffi/src/r1_4_tests.rs`

| Исходная проверка | Открытие | Что сохранить и проверить |
|---|---|---|
| [`a_damaged_journal_snapshot_no_longer_locks_the_core`](https://github.com/Puflik/Plinth/blob/65026f020429868490599e49609ef6d5d66510d1/core/ffi/src/r1_4_tests.rs#L55) | Остановить | Повреждён снимок. Сохранить лайк, плейлист Road и запись в нём при отдельном восстановлении. |
| [`the_folder_copy_made_before_the_damage_is_read_and_not_overwritten`](https://github.com/Puflik/Plinth/blob/65026f020429868490599e49609ef6d5d66510d1/core/ffi/src/r1_4_tests.rs#L84) | Остановить | После повреждения не перезаписывать старое зеркало. Проверить разные имена и один найденный лайк. |
| [`with_the_database_gone_too_the_folder_copy_brings_everything_back`](https://github.com/Puflik/Plinth/blob/65026f020429868490599e49609ef6d5d66510d1/core/ffi/src/r1_4_tests.rs#L106) | Остановить | При утрате базы оставить возможность явного импорта на чистой установке. Проверить плейлист, лайк и повторный импорт. |
| [`a_journal_from_a_newer_app_still_stops_the_core_and_stays_untouched`](https://github.com/Puflik/Plinth/blob/65026f020429868490599e49609ef6d5d66510d1/core/ffi/src/r1_4_tests.rs#L134) | Оставить | Сохранить ошибку Storage для более нового формата и все исходники после двух попыток. |
| [`after_starting_over_the_next_open_is_ordinary`](https://github.com/Puflik/Plinth/blob/65026f020429868490599e49609ef6d5d66510d1/core/ffi/src/r1_4_tests.rs#L156) | Остановить | После отдельно завершённого восстановления проверить обычный повторный запуск с лайком без повторного карантина. |
| [`a_journal_started_over_with_nothing_to_carry_says_so`](https://github.com/Puflik/Plinth/blob/65026f020429868490599e49609ef6d5d66510d1/core/ffi/src/r1_4_tests.rs#L179) | Остановить | Исключить автоматический старт с пустой историей. Отчёт о восстановлении пустого набора проверить отдельно. |

### `core/ffi/src/r9b_tests.rs`

| Исходная проверка | Открытие | Что сохранить и проверить |
|---|---|---|
| [`reads_keep_working_after_a_panic_when_the_journal_cannot_be_saved`](https://github.com/Puflik/Plinth/blob/65026f020429868490599e49609ef6d5d66510d1/core/ffi/src/r9b_tests.rs#L29) | Оставить | После паники и временного запрета записи по-прежнему доступны чтение и все три лайка после повторного открытия. |
| [`the_core_opens_with_a_damaged_tail_when_nothing_can_be_written`](https://github.com/Puflik/Plinth/blob/65026f020429868490599e49609ef6d5d66510d1/core/ffi/src/r9b_tests.rs#L57) | Остановить | При повреждении третьего кадра не обрезать журнал. Сохранить базу со всеми четырьмя подтверждёнными лайками. |

### `core/ffi/src/api/r9e_tests.rs`

| Исходная проверка | Открытие | Что сохранить и проверить |
|---|---|---|
| [`a_copy_made_before_the_damage_does_not_bring_back_what_was_deleted_since`](https://github.com/Puflik/Plinth/blob/65026f020429868490599e49609ef6d5d66510d1/core/ffi/src/api/r9e_tests.rs#L99) | Остановить | Импорт устаревшей копии не должен вернуть снятый лайк, оценку или удалённый Road. Новых данных нет, принято ноль копий. |
| [`a_reinstall_that_restores_both_copies_leaves_the_deletions_in_place`](https://github.com/Puflik/Plinth/blob/65026f020429868490599e49609ef6d5d66510d1/core/ffi/src/api/r9e_tests.rs#L124) | Остановить | Импорт обеих копий в любом порядке принимает одну. Все три удаления сохраняются. |
| [`two_corruptions_in_a_row_keep_both_old_copies_aside`](https://github.com/Puflik/Plinth/blob/65026f020429868490599e49609ef6d5d66510d1/core/ffi/src/api/r9e_tests.rs#L155) | Остановить | Проверить оба повреждения по отдельности. После двух завершённых восстановлений обе старые копии целы, Road не возвращается. |
| [`the_old_copies_give_back_the_passports_of_tracks_missing_from_the_catalog`](https://github.com/Puflik/Plinth/blob/65026f020429868490599e49609ef6d5d66510d1/core/ffi/src/api/r9e_tests.rs#L183) | Остановить | Сохранить повторную привязку Kino по паспорту, лайк и отсутствие оценки Queen. Повторный импорт ничего не добавляет. |
| [`the_new_name_of_the_installation_is_whole_after_the_journal_started_over`](https://github.com/Puflik/Plinth/blob/65026f020429868490599e49609ef6d5d66510d1/core/ffi/src/api/r9e_tests.rs#L228) | Остановить | При отказе сохранить прежний идентификатор. При явной смене проверить новый UUID и отсутствие device.tmp. |

### `core/ffi/src/api/r9f_tests.rs`

| Исходная проверка | Открытие | Что сохранить и проверить |
|---|---|---|
| [`a_fresh_installation_has_nothing_pending`](https://github.com/Puflik/Plinth/blob/65026f020429868490599e49609ef6d5d66510d1/core/ffi/src/api/r9f_tests.rs#L55) | Оставить | Новая установка не ожидает восстановления. |
| [`a_journal_started_over_with_nothing_carried_stays_pending_until_restored`](https://github.com/Puflik/Plinth/blob/65026f020429868490599e49609ef6d5d66510d1/core/ffi/src/api/r9f_tests.rs#L66) | Остановить | Повреждение не создаёт отметку. Подготовленная отметка переживает перезапуск, успешное восстановление одной копии снимает её. |
| [`a_journal_started_over_from_the_database_is_not_pending`](https://github.com/Puflik/Plinth/blob/65026f020429868490599e49609ef6d5d66510d1/core/ffi/src/api/r9f_tests.rs#L89) | Остановить | После отдельного переноса из базы проверить данные и отсутствие отметки. |
| [`restoring_nothing_keeps_the_mark`](https://github.com/Puflik/Plinth/blob/65026f020429868490599e49609ef6d5d66510d1/core/ffi/src/api/r9f_tests.rs#L106) | Остановить | Пустой или нечитаемый импорт не должен снимать отметку и менять данные. |
| [`dismissing_clears_the_mark_and_may_be_repeated`](https://github.com/Puflik/Plinth/blob/65026f020429868490599e49609ef6d5d66510d1/core/ffi/src/api/r9f_tests.rs#L125) | Остановить | Дважды отклонить восстановление, проверить отсутствие отметки после перезапуска. |
| [`the_mark_stays_out_of_the_journal_folder`](https://github.com/Puflik/Plinth/blob/65026f020429868490599e49609ef6d5d66510d1/core/ffi/src/api/r9f_tests.rs#L142) | Остановить | Штатная запись создаёт отметку рядом с device, за пределами каталога журнала. |
| [`a_mark_that_cannot_be_written_does_not_stop_the_core`](https://github.com/Puflik/Plinth/blob/65026f020429868490599e49609ef6d5d66510d1/core/ffi/src/api/r9f_tests.rs#L160) | Остановить | Сохранить препятствующий записи каталог. Отдельно проверить, что сбой записи отметки не ломает чтение. |

### `core/ffi/src/journal_loss_tests.rs`

| Исходная проверка | Открытие | Что сохранить и проверить |
|---|---|---|
| [`intact_compacted_journal_keeps_exact_data_twice`](https://github.com/Puflik/Plinth/blob/65026f020429868490599e49609ef6d5d66510d1/core/ffi/src/journal_loss_tests.rs#L13) | Оставить | Целый снимок дважды даёт точные данные и штатный отчёт. |
| [`intact_snapshot_and_newer_tail_keep_exact_data_twice`](https://github.com/Puflik/Plinth/blob/65026f020429868490599e49609ef6d5d66510d1/core/ffi/src/journal_loss_tests.rs#L18) | Оставить | Целый снимок с новыми записями хвоста дважды даёт полную проекцию. |
| [`damaged_snapshot_recovers_sqlite_data_and_preserves_input_twice`](https://github.com/Puflik/Plinth/blob/65026f020429868490599e49609ef6d5d66510d1/core/ffi/src/journal_loss_tests.rs#L23) | Остановить | Не исправлять повреждённый снимок при открытии. Сохранить целиком непустую базу и снимок. |
| [`missing_journal_directory_keeps_intact_sqlite_data_twice`](https://github.com/Puflik/Plinth/blob/65026f020429868490599e49609ef6d5d66510d1/core/ffi/src/journal_loss_tests.rs#L33) | Остановить | Не создавать утраченный каталог журнала при наличии базы. |
| [`empty_replacement_journal_keeps_intact_sqlite_data_twice`](https://github.com/Puflik/Plinth/blob/65026f020429868490599e49609ef6d5d66510d1/core/ffi/src/journal_loss_tests.rs#L38) | Остановить | Не заполнять пустой каталог, подменивший журнал. |
| [`missing_compacted_snapshot_keeps_intact_sqlite_data_twice`](https://github.com/Puflik/Plinth/blob/65026f020429868490599e49609ef6d5d66510d1/core/ffi/src/journal_loss_tests.rs#L43) | Остановить | Не создавать пропавший снимок после свёртки. |
| [`missing_only_tail_keeps_intact_sqlite_data_twice`](https://github.com/Puflik/Plinth/blob/65026f020429868490599e49609ef6d5d66510d1/core/ffi/src/journal_loss_tests.rs#L48) | Остановить | До первой свёртки потерян единственный хвост. Сохранить базу. |
| [`missing_snapshot_with_newer_tail_keeps_intact_sqlite_data_twice`](https://github.com/Puflik/Plinth/blob/65026f020429868490599e49609ef6d5d66510d1/core/ffi/src/journal_loss_tests.rs#L53) | Остановить | При утрате снимка сохранить и более новый хвост, и базу. |
| [`missing_newer_tail_above_old_snapshot_keeps_latest_data_twice`](https://github.com/Puflik/Plinth/blob/65026f020429868490599e49609ef6d5d66510d1/core/ffi/src/journal_loss_tests.rs#L58) | Остановить | При утрате новых кадров сохранить старый снимок и свежую базу. |
| [`new_empty_installation_stays_empty_without_recovery_twice`](https://github.com/Puflik/Plinth/blob/65026f020429868490599e49609ef6d5d66510d1/core/ffi/src/journal_loss_tests.rs#L63) | Оставить | На новой установке дважды открыть пустую библиотеку без признаков восстановления. |
| [`lagging_sqlite_recovers_new_operations_from_snapshot_and_tail_twice`](https://github.com/Puflik/Plinth/blob/65026f020429868490599e49609ef6d5d66510d1/core/ffi/src/journal_loss_tests.rs#L68) | Остановить | Не дописывать отставшую базу из более свежих снимка и хвоста при запуске. |
| [`lagging_sqlite_does_not_resurrect_deletions_from_newer_tail_twice`](https://github.com/Puflik/Plinth/blob/65026f020429868490599e49609ef6d5d66510d1/core/ffi/src/journal_loss_tests.rs#L75) | Остановить | Не переписывать отставшую базу. При отдельном слиянии сохранить удаления из хвоста. |
| [`lagging_sqlite_does_not_resurrect_deletions_from_newer_snapshot_twice`](https://github.com/Puflik/Plinth/blob/65026f020429868490599e49609ef6d5d66510d1/core/ffi/src/journal_loss_tests.rs#L82) | Остановить | Сохранить обе версии. При отдельном слиянии сохранить удаления из снимка. |
| [`missing_tail_does_not_resurrect_unlike_removed_entry_or_deleted_playlist_twice`](https://github.com/Puflik/Plinth/blob/65026f020429868490599e49609ef6d5d66510d1/core/ffi/src/journal_loss_tests.rs#L89) | Остановить | После потери хвоста сохранить в базе снятый лайк, удаление записи и плейлиста. |
| [`missing_journal_keeps_deletions_and_new_operations_in_sqlite_twice`](https://github.com/Puflik/Plinth/blob/65026f020429868490599e49609ef6d5d66510d1/core/ffi/src/journal_loss_tests.rs#L94) | Остановить | После полной потери журнала сохранить удаления и новые операции в базе. |
| [`damaged_snapshot_does_not_resurrect_sqlite_deletions_twice`](https://github.com/Puflik/Plinth/blob/65026f020429868490599e49609ef6d5d66510d1/core/ffi/src/journal_loss_tests.rs#L99) | Остановить | Не заменять базу с удалениями повреждённым снимком. |

### `core/ffi/src/session.rs`

| Исходная проверка | Открытие | Что сохранить и проверить |
|---|---|---|
| [`a_fresh_core_has_nothing_to_restore`](https://github.com/Puflik/Plinth/blob/65026f020429868490599e49609ef6d5d66510d1/core/ffi/src/session.rs#L349) | Оставить | Чистый запуск без ложных признаков восстановления. |
| [`the_device_is_the_same_on_every_open`](https://github.com/Puflik/Plinth/blob/65026f020429868490599e49609ef6d5d66510d1/core/ffi/src/session.rs#L364) | Оставить | Повторные открытия сохраняют тот же идентификатор установки. |
| [`the_same_files_open_once`](https://github.com/Puflik/Plinth/blob/65026f020429868490599e49609ef6d5d66510d1/core/ffi/src/session.rs#L377) | Оставить | Сохранить точную ошибку занятого каталога и все исходные файлы. |
| [`user_data_survives_a_reopen`](https://github.com/Puflik/Plinth/blob/65026f020429868490599e49609ef6d5d66510d1/core/ffi/src/session.rs#L389) | Оставить | Лайк переживает открытие без сообщения о восстановлении. |
| [`a_deleted_database_comes_back_from_the_journal`](https://github.com/Puflik/Plinth/blob/65026f020429868490599e49609ef6d5d66510d1/core/ffi/src/session.rs#L401) | Остановить | При отсутствии базы не создавать её автоматически из журнала. Проверить восстановление отдельно. |
| [`a_corrupted_database_is_recovered_without_loss`](https://github.com/Puflik/Plinth/blob/65026f020429868490599e49609ef6d5d66510d1/core/ffi/src/session.rs#L417) | Остановить | При повреждении базы не отправлять её в карантин до принятия решения. Сохранить журнал. |
| [`a_panic_mid_call_does_not_break_the_core`](https://github.com/Puflik/Plinth/blob/65026f020429868490599e49609ef6d5d66510d1/core/ffi/src/session.rs#L437) | Оставить | Паника внутри работающего ядра не препятствует следующим операциям. |

### `core/ffi/src/r1_5_tests.rs`

| Исходная проверка | Открытие | Что сохранить и проверить |
|---|---|---|
| [`a_failed_migration_does_not_lock_the_person_out`](https://github.com/Puflik/Plinth/blob/65026f020429868490599e49609ef6d5d66510d1/core/ffi/src/r1_5_tests.rs#L14) | Остановить | При противоречии версии схемы и таблиц не запускать миграцию исходника. Сохранить проверки штатных миграций. |

### `core/ffi/src/r1_12_tests.rs`

| Исходная проверка | Открытие | Что сохранить и проверить |
|---|---|---|
| [`the_core_opens_without_waiting_for_the_check`](https://github.com/Puflik/Plinth/blob/65026f020429868490599e49609ef6d5d66510d1/core/ffi/src/r1_12_tests.rs#L65) | Остановить | Порча уже есть до открытия. На исправной базе с 2000 треками проверить лайк и измерить задержку запуска. |
| [`damage_found_after_opening_is_repaired_on_the_next_open`](https://github.com/Puflik/Plinth/blob/65026f020429868490599e49609ef6d5d66510d1/core/ffi/src/r1_12_tests.rs#L79) | Остановить | Отдельно обнаружить порчу после открытия, проверить чтение лайка и сохранность отметки при следующем запуске. |
| [`the_check_runs_only_when_due_and_once`](https://github.com/Puflik/Plinth/blob/65026f020429868490599e49609ef6d5d66510d1/core/ffi/src/r1_12_tests.rs#L102) | Оставить | Сохранить периодичность проверки целостности и отсутствие ложной отметки. |

### `core/ffi/src/api/online_api.rs`

| Исходная проверка | Открытие | Что сохранить и проверить |
|---|---|---|
| [`a_liked_online_track_is_back_right_after_a_damaged_database`](https://github.com/Puflik/Plinth/blob/65026f020429868490599e49609ef6d5d66510d1/core/ffi/src/api/online_api.rs#L778) | Остановить | Повреждение базы с сетевым лайком. Проверить отдельно возврат In My Dreams без сканирования файлов. |
| [`a_liked_online_track_comes_back_with_a_journal_from_the_backup`](https://github.com/Puflik/Plinth/blob/65026f020429868490599e49609ef6d5d66510d1/core/ffi/src/api/online_api.rs#L795) | Остановить | Android вернул только журнал. Сохранить его и отсутствие базы и device. Требуется доступное восстановление сетевого лайка без сканирования. |

## До изменения тестов

1. Astra max и координатор отдельно проверяют перенос Android, совместимость старых схем, стоимость полной проверки при запуске и предложенные 37 замен. Дополнительно затронуты `r1_5_tests.rs`, `r1_12_tests.rs` и только тестовые разделы `session.rs` и `api/online_api.rs`.
2. В будущих проверках различить новый каталог, подтверждённое совпадение, отсутствие обязательного файла, ошибку доступа и неизвестный формат. Сравнить все синхронизируемые данные с учётом WAL. Проверить обе стороны расхождения, включая одинаковые идентификаторы и номера операций. Сохранить исправные установки, в том числе пустые после удалений.
3. Для каждой точки прерывания доказать отсутствие записи в исходники, миграции, усечения журнала, переноса файлов и изменения счётчика запусков. Отдельно учесть незавершённую свёртку и переименование. Не выбирать копию только по номеру операции.
4. После согласования Sol готовит отдельный коммит задания и тестов, подтверждает падения на прежнем коде. Перед реализацией требуется проверка новой защиты Astra max. Локализованное объяснение в Android остаётся отдельной задачей.
