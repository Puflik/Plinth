# PLNM UniFFI: итоговое ревью сохранности

- **Блокеров реализации в назначенном объёме нет; проверенный SHA: `a616569f503739346c80d2077ef2b11e23453eca`.**
- Фактический ревьюер: `gpt-6-astra`, effort `max`, 2026-12-31.
- База реализации: `6378f96f8b37e1c5dd85439a73db4020a1be4464`; protected baseline: `7c358d332e768b0df15ebf57969b5a6adab837d3`.
- Прочитаны AGENTS, README, AGENT_ROLES, задание и предварительный допуск `journal-plnm-preview-pre-20261231.md`; независимо проверены все 150 строк нового модуля и diff регистрации/re-exports. Принятый strict inspector повторно не исследовался; граф/CODEX сверены координатором, граф отстаёт.

## Проверенные инварианты

- `plnm_preview.rs:92–116`: count/source budget и checked-суммы полных content/UTF-8 имён проверяются до выделения NamedPlnm, копирования строк и вызова strict. Сохраняется потолок 256 MiB; `usize::try_from(...).unwrap_or(usize::MAX)` не обрезает большие u64 limits. Пустой source после preflight даёт Parse; превышения — Storage.
- `:114–140`: в `strict::inspect_plnm` поступает весь набор; ни отбора копий, ни tolerant fallback нет. Ошибка любой копии отвергает набор. Все три relations, signed millis, отдельные counts и порядок superseded принятого inspector сохраняются. Сообщения ошибок фиксированные, без source/имён; Malformed/Incomplete → Unavailable, Unsupported/ResourceLimit → Storage.
- `:80–87`: каждый recheck сначала выполняет тот же полный preflight/strict с сохранёнными limits, даже при ином source. Затем сравнивает literal source, число файлов и для каждого исходного уникального имени весь `Vec<u8>`; строгая уникальность имён и одинаковое количество обеспечивают равенство наборов независимо от порядка. Сравнение не опирается на summary, время или counts; изменение/исчезновение marker также не теряется.
- `:59–88`: исходный input/limits/summary принадлежат объекту, recheck принимает `&self`, summary клонируется. Повторы, false/Err и изменение полученного DTO не меняют предложение. Каждый экспорт обёрнут `panic::guard`; обещания обработки allocator abort нет.
- Обрыв не оставляет частичной записи: модуль не открывает source/Core/Journal/Database и не пишет на диск. Потеря временного объекта не меняет originals/private state. Ok/true не выполняют recovery/activation; полнота внешнего захвата остаётся границей вызывающей стороны.
- Совместимость: `lib.rs` добавляет только production module и семь re-exports; существующие API, форматы и зависимости не меняются.

## Защита и проверки

- HEAD совпал с указанным SHA, worktree чистый. Diff `6378f96..a616569` ограничен двумя разрешёнными Rust-файлами и отчётом исполнителя в задаче; `git diff --check` PASS.
- `git diff 7c358d3 a616569 -- core/ffi/src/plnm_preview_tests.rs` пуст. Test-only регистрация сохранена в просмотренном diff lib.rs; предварительное ревью уже подтвердило её исходный baseline. Защищённые тесты не добавлялись, baseline не меняется.
- По сведениям координатора: targeted 8/8 PASS; полный FFI 313/314, единственное падение — прежний M110; clippy/fmt PASS; generated Kotlin на эмуляторе Android 35 PASS. Эти прогоны самостоятельно не повторялись по назначению; зелёный полный FFI/CI не заявляется.
- Изменён только этот отчёт; production, тесты, коммиты, сборки и релизы не выполнялись.
