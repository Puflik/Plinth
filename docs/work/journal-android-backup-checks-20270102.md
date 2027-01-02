# Восстановление на Android после исправления тестового каталога

## Что сравнили

На одном временном Plinth_API_30 в режиме без сохранения состояния
выполнили полный пакет `io.github.puflik.plinth.backup` дважды.
Приложение githubDebug из e6ebb4b между прогонами не менялось.
Заменили только APK инструментальных тестов на сборку
[a6bdd55](https://github.com/Puflik/Plinth/commit/a6bdd55c92a059dedee4444f1f256f03d22711b0).
Установленный base.apk сверили с локальной сборкой и между прогонами.
SHA-256 в обоих случаях равен
`8168266bdfe02c331acef4861109249e3a7b6efcdfb0e83ab157d6e592caed53`.

Сопоставили полные пары класс/метод и итоговый статус каждой пары.
Дублей, пропусков и новых отказов нет.

| Набор | Прошло до | Прошло после |
|---|---:|---:|
| CoreJournalMirrorContractTest | 0/9 | 9/9 |
| ReinstallRestoreTest | 0/2 | 2/2 |
| SafPlnmCaptureContractTest | 7/7 | 7/7 |
| SafPlnmCursorTest | 9/9 | 9/9 |
| Всего | 16/27 | 27/27 |

Детали остались в ворктри journal-saf-cursor, под
`build/plinth-saf-check-20270102` в instrument-ab-before.log,
instrument-ab-after.log и apk-before.txt, apk-after.txt.
После сравнения тестовый эмулятор и его отдельный сервер ADB остановлены.

## Границы изменения

Ветка work/journal-backup-path основана на e6ebb4b. План c0d2ac1,
защищённая опора a460608, отчёт a6bdd55. Сверка имён файлов от e6ebb4b
подтверждает изменение только двух мест создания установки, новый
BackupTestDirectory.kt и файл задания. От a460608 до a6bdd55 дерева
androidTest изменения не коснулись. Код приложения и Rust прежние.
Решение по допуску системного пути подробно описано в
[ревью стенда](journal-android-backup-paths-20270102.md).

В ворктри journal-backup-path на Windows первый запуск без cargoNdkBuild
остановился на mergeGithubDebugJniLibFolders. Штатный повтор для четырёх
ABI успешно завершил ktlintCheck, detekt, lintGithubDebug и
assembleGithubDebugAndroidTest. Журналы находятся в
`build/plinth-backup-check-20270102` в check.log и with-ndk.log.

На a6bdd55 [Android CI](https://github.com/Puflik/Plinth/actions/runs/53290342785/job/165033101557)
завершился успешно. [Astra приняла изменение стенда](journal-android-backup-paths-post-20270102.md).

## Ограничение для продукта

Тесты переустановки проверяют прежнее поведение. Они не требуют показать
выбор до первого открытия Core. На a6bdd55 [проверка Rust M110](https://github.com/Puflik/Plinth/actions/runs/53290342785/job/165033101808)
снова обнаружила, что после возврата снимка и хвоста журнала без SQLite
и device оба вызова Core::open вернули Ok и создали новые файлы до выбора.
Исправление тестовой директории не разрешает слияние или выпуск.
