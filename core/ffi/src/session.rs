//! Ядро как объект (A3): база, журнал и файлы в одном каталоге данных
//! приложения. Kotlin открывает его один раз и держит всё время работы.
//!
//! - `library.db` — база: каталог и проекция журнала (B, C3);
//! - `journal/` — журнал, источник правды (ADR 0007). Его и только его
//!   зеркалит C4 и сохраняет Auto Backup;
//! - `device` — идентификатор этой установки, автор операций журнала. Лежит
//!   вне журнала: восстановленный на новом телефоне журнал не делает новую
//!   установку старой;
//! - `restore-pending` — пометка (Р9е): журнал начат заново пустым, и данные не
//!   вернулись. Рядом с `device`, а не в журнале: Auto Backup и перенос на новый
//!   телефон её не уносят;
//! - `lock` — замок: два ядра на одних файлах — два писателя одного журнала.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock, TryLockError};

use plinth_library::db::{Checked, Database, IntegrityCheck};
use plinth_providers::Registry;
use plinth_sync::journal::{
    CatchUp, Journal, Op, catch_up, damaged_snapshot, describe_missing, rebuild, record_and_project, relink, start_over,
};
use plinth_types::{CoreError, DeviceId};

use crate::panic;
use crate::types::{IntegrityOutcome, StartupReport};

pub(crate) const DATABASE: &str = "library.db";
pub(crate) const JOURNAL: &str = "journal";
pub(crate) const DEVICE: &str = "device";
/// Пометка «журнал начат заново пустым, данные не вернулись» (Р9е).
pub(crate) const RESTORE_PENDING: &str = "restore-pending";
const LOCK: &str = "lock";

#[derive(uniffi::Object)]
pub struct Core {
    state: Mutex<State>,
    /// Каталог данных: рядом с базой лежат `device` и пометка `restore-pending`.
    dir: PathBuf,
    /// Скан идёт один: два разом добавили бы одни файлы дважды.
    scan: Mutex<()>,
    report: StartupReport,
    /// Файл базы: плановая проверка читает его на своём соединении (Р1.12).
    database: PathBuf,
    /// Очередь плановой проверки целостности пришла на это открытие и ещё не
    /// пройдена: [`Core::check_integrity`] снимает флаг — проверка раз за запуск.
    integrity_due: AtomicBool,
    /// Онлайн-источники (E3): реестр провайдеров поверх транспорта Kotlin;
    /// `None` — выключены. Отдельно от `state`: запрос в сеть не держит базу.
    online: RwLock<Option<Arc<Registry>>>,
    /// Замок держится, пока жив объект; закрытие файла его снимает.
    _lock: File,
}

pub(crate) struct State {
    pub(crate) db: Database,
    pub(crate) journal: Journal,
}

#[uniffi::export]
impl Core {
    /// Открывает ядро в каталоге `data_dir`, создавая его при первом запуске.
    ///
    /// Испорченная база, как и база, на которой не прошла миграция,
    /// откладывается в сторону и создаётся заново, отставшая от журнала —
    /// пересобирается из него; что из этого было, говорит
    /// [`Core::startup_report`]. Повреждённый или неполный существующий снимок
    /// журнала при неуспешной проверке полного журнала останавливает открытие
    /// с `Unavailable`, сохраняя исходные файлы. Порчу находит и проверка прошлого запуска
    /// ([`Core::check_integrity`]): она оставляет метку, при которой открытие
    /// возвращает `Unavailable`, сохраняя исходные файлы. Саму плановую проверку открытие не делает — её зовут
    /// после него. Ошибка — каталог уже открыт (`Unavailable`),
    /// журнал новее приложения или его файл не прочесть, база новее приложения, сбой
    /// среды при копии или миграции (место, права, блокировка: файлы не
    /// тронуты, следующий запуск повторит), миграция не прошла на только что
    /// созданной базе (`Storage`).
    #[uniffi::constructor]
    pub fn open(data_dir: String) -> Result<Arc<Self>, CoreError> {
        panic::guard(|| Self::open_at(Path::new(&data_dir)).map(Arc::new))
    }

    pub fn startup_report(&self) -> Result<StartupReport, CoreError> {
        panic::guard(|| Ok(self.report))
    }

    /// Плановая проверка целостности базы (раз в 20 запусков), которую открытие
    /// не делает: Kotlin зовёт её в фоне после открытия. Идёт на своём
    /// соединении только для чтения и замков ядра не берёт — остальные вызовы
    /// не ждут. Не очередь этого запуска или уже проверено — `NotDue`, файл не
    /// читается. Порча — `Damaged`: ядро работает дальше, а следующее открытие
    /// возвращает `Unavailable`, сохраняя исходные файлы (метка рядом с базой). Ошибка —
    /// проверка не смогла прочесть файл или записать метку; повторять её в
    /// этом запуске не нужно.
    pub fn check_integrity(&self) -> Result<IntegrityOutcome, CoreError> {
        panic::guard(|| {
            if !self.integrity_due.swap(false, Ordering::AcqRel) {
                return Ok(IntegrityOutcome::NotDue);
            }
            match Database::check_file(&self.database)? {
                Checked::Healthy => Ok(IntegrityOutcome::Healthy),
                Checked::Damaged { reason } => {
                    log::warn!("core: damage found; the database is replaced on the next open: {reason}");
                    Ok(IntegrityOutcome::Damaged)
                }
            }
        })
    }
}

impl Core {
    fn open_at(dir: &Path) -> Result<Self, CoreError> {
        #[cfg(target_os = "android")]
        let android_dir = android_core_directory(dir)?;
        #[cfg(target_os = "android")]
        let dir = android_dir.as_ref();
        fs::create_dir_all(dir).map_err(|e| io_error("create data dir", &e))?;
        let lock = lock(dir)?;
        match fs::symlink_metadata(dir.join(format!("{DATABASE}.damaged"))) {
            Ok(_) => {
                return Err(CoreError::unavailable(
                    "Невозможно определить актуальные данные библиотеки. Доступные исходные файлы сохранены.",
                ));
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(io_error("inspect database damage mark", &error)),
        }
        refuse_equal_mark_conflict(dir)?;
        let device = device(dir)?;
        let database = dir.join(DATABASE);
        let opened = Database::open(&database, IntegrityCheck::Scheduled)?;
        if let Some(recovery) = &opened.recovery {
            log::warn!(
                "core: the database was damaged or could not be migrated and is kept aside: {}",
                recovery.reason
            );
        }
        let (mut journal, journal_started_over) = open_journal(dir, device, &opened.db)?;
        let rebuilt = catch_up(&journal, &opened.db)? == CatchUp::Rebuilt;
        // Журнал до C4: трекам с данными — паспорта, иначе переустановка их не узнает.
        if let Err(error) = describe_missing(&mut journal, &opened.db) {
            log::error!("core: describing tracks of the journal failed: {error}");
        }
        // База пересобрана без каталога (порча, журнал из Auto Backup): сетевые
        // треки журнала заводятся по паспортам сразу — без разрешения на музыку
        // скана, который их перепривязал бы, не будет. Файлы узнает скан.
        if rebuilt && let Err(error) = relink(&mut journal, &opened.db) {
            log::error!("core: relink after a rebuild failed: {error}");
        }
        let report = StartupReport {
            database_recovered: opened.recovery.is_some(),
            // Пустой журнал «пересобирается» и при первом запуске — это не восстановление.
            restored_from_journal: rebuilt && journal.mark().seq > 0,
            journal_started_over,
        };
        log::info!("core opened: {report:?}, schema v{}", opened.db.schema_version()?);
        Ok(Self {
            state: Mutex::new(State { db: opened.db, journal }),
            dir: dir.to_owned(),
            scan: Mutex::new(()),
            report,
            database,
            integrity_due: AtomicBool::new(opened.integrity_due),
            online: RwLock::new(None),
            _lock: lock,
        })
    }

    /// Работа с базой и журналом под замком. Паника в прошлом вызове могла
    /// оставить документ журнала впереди файла и базы. Тогда сначала всё
    /// выравнивается по журналу в памяти: снимок на диск, проекция заново.
    pub(crate) fn with<T>(&self, work: impl FnOnce(&mut State) -> Result<T, CoreError>) -> Result<T, CoreError> {
        let mut state = match self.state.lock() {
            Ok(state) => state,
            Err(poisoned) => {
                let mut state = poisoned.into_inner();
                log::warn!("core: a call panicked mid-way; saving the journal and rebuilding the projection");
                // Место могло кончиться: чтения и следующие записи не должны от этого отказывать.
                // Журнал помнит, что на диске не всё (следующая правка положит всё снимком), а
                // отставшую проекцию догонит метка журнала.
                if let Err(error) = state.journal.compact() {
                    log::warn!("core: the journal was not saved after the panic, the next write retries: {error}");
                }
                if let Err(error) = rebuild(&state.journal, &state.db) {
                    log::warn!("core: the projection was not rebuilt after the panic, the next write retries: {error}");
                }
                self.state.clear_poison();
                state
            }
        };
        work(&mut state)
    }

    /// Реестр онлайн-источников; выключены — `None`.
    pub(crate) fn online(&self) -> Option<Arc<Registry>> {
        self.online.read().unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub(crate) fn set_online(&self, registry: Option<Arc<Registry>>) {
        *self.online.write().unwrap_or_else(PoisonError::into_inner) = registry;
    }

    /// Право на скан; пока оно у кого-то, второй скан — `Unavailable`.
    pub(crate) fn scanning(&self) -> Result<MutexGuard<'_, ()>, CoreError> {
        match self.scan.try_lock() {
            Ok(guard) => Ok(guard),
            Err(TryLockError::WouldBlock) => Err(CoreError::unavailable("core: a scan is already running")),
            // Прошлый скан упал паникой: его записанные пачки целы, новый может идти.
            Err(TryLockError::Poisoned(poisoned)) => Ok(poisoned.into_inner()),
        }
    }

    /// Операция пользователя: в журнал, затем в базу.
    pub(crate) fn record(&self, op: &Op) -> Result<(), CoreError> {
        panic::guard(|| self.with(|state| record_and_project(&mut state.journal, &state.db, op)))
    }

    /// Журнал начат заново пустым, и данные не вернулись (Р9е). Пометка — **файл**: каталог на её
    /// месте пометкой не считается.
    pub(crate) fn is_restore_pending(&self) -> bool {
        self.dir.join(RESTORE_PENDING).is_file()
    }

    /// Снимает пометку: данные вернулись или человек от них отказался. Пометки нет — не ошибка,
    /// повтор безвреден.
    pub(crate) fn clear_restore_pending(&self) -> Result<(), CoreError> {
        let path = self.dir.join(RESTORE_PENDING);
        if !path.is_file() {
            return Ok(());
        }
        match fs::remove_file(&path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(io_error("clear restore-pending", &error)),
            _ => Ok(()),
        }
    }

    #[cfg(test)]
    pub(crate) fn panic_inside_the_lock(&self) -> Result<(), CoreError> {
        panic::guard(|| self.with(|_| panic!("on purpose, inside the lock")))
    }
}

// Android exposes user 0 through a system alias. Trust only its exact fixed
// target and app-private core shape; all resulting components are still checked.
#[cfg(target_os = "android")]
fn android_core_directory(dir: &Path) -> Result<std::borrow::Cow<'_, Path>, CoreError> {
    let unchanged = || std::borrow::Cow::Borrowed(dir);
    let Some(package) = dir
        .to_str()
        .and_then(|path| path.strip_prefix("/data/user/0/"))
        .and_then(|suffix| suffix.strip_suffix("/files/core"))
    else {
        return Ok(unchanged());
    };
    if package.is_empty() || package == "." || package == ".." || package.contains('/') {
        return Ok(unchanged());
    }
    let alias = Path::new("/data/user/0");
    if !startup_metadata(alias)?.is_some_and(|metadata| metadata.file_type().is_symlink()) {
        return Ok(unchanged());
    }
    let target = fs::read_link(alias).map_err(|error| io_error("inspect Android data alias", &error))?;
    if target.as_os_str() != std::ffi::OsStr::new("/data/data") {
        return Ok(unchanged());
    }
    Ok(std::borrow::Cow::Owned(Path::new("/data/data").join(package).join("files/core")))
}

// Refuse proven ambiguity without opening original SQLite/Journal handles.
// A proven malformed/incomplete snapshot also refuses without changing inputs.
fn refuse_equal_mark_conflict(dir: &Path) -> Result<(), CoreError> {
    use plinth_library::db::startup_probe::{ProbeError, SqliteFiles, probe_sqlite};
    use plinth_sync::journal::inspect::{InspectError, JournalInput, inspect_journal};

    let absolute = std::path::absolute(dir).map_err(|e| io_error("resolve startup directory", &e))?;
    let mut directories = Vec::new();
    let mut component = PathBuf::new();
    for part in absolute.components() {
        component.push(part);
        let metadata = fs::symlink_metadata(&component).map_err(|e| io_error("inspect startup directory", &e))?;
        if !metadata.is_dir() {
            return Err(CoreError::storage("core: startup path component is not an ordinary directory"));
        }
        directories.push((component.clone(), Some(metadata)));
    }
    let journal = absolute.join(JOURNAL);
    let metadata = startup_metadata(&journal)?;
    if metadata.as_ref().is_some_and(|m| !m.is_dir()) {
        return Err(CoreError::storage("core: journal is not an ordinary directory"));
    }
    directories.push((journal.clone(), metadata));

    // Fixed names bound enumeration to six files; include every SQLite sidecar.
    let paths = [
        absolute.join(DATABASE),
        absolute.join(format!("{DATABASE}-wal")),
        absolute.join(format!("{DATABASE}-shm")),
        absolute.join(DEVICE),
        journal.join("snapshot"),
        journal.join("tail"),
    ];
    let mut sources = Vec::new();
    let mut total = 0_u64;
    const MAX_CAPTURE_BYTES: u64 = 256 * 1024 * 1024;
    for (index, path) in paths.into_iter().enumerate() {
        let metadata = startup_metadata(&path)?;
        if let Some(m) = &metadata {
            if !m.is_file() {
                return Err(CoreError::storage("core: startup source is not an ordinary file"));
            }
            let limit = if index == 3 { 4096 } else { MAX_CAPTURE_BYTES };
            if m.len() > limit {
                return Err(CoreError::storage("core: startup source exceeds capture budget"));
            }
            total = total.checked_add(m.len()).ok_or_else(|| CoreError::storage("core: startup capture overflow"))?;
            if total > MAX_CAPTURE_BYTES {
                return Err(CoreError::storage("core: startup sources exceed total capture budget"));
            }
        }
        sources.push(StartupSource { path, metadata, bytes: None });
    }
    // All sizes are checked before any file is opened or allocated.
    for source in &mut sources {
        source.capture()?;
    }
    if let Some(bytes) = &sources[3].bytes {
        let text = std::str::from_utf8(bytes).map_err(|_| CoreError::storage("core: invalid existing device id"))?;
        text.trim().parse::<DeviceId>().map_err(|_| CoreError::storage("core: invalid existing device id"))?;
    }
    validate_startup_capture(&directories, &sources)?;

    let sql = match sources[0].bytes.take() {
        Some(database) => {
            let files = SqliteFiles { database, wal: sources[1].bytes.take(), shm: sources[2].bytes.take() };
            let parent = absolute.parent().ok_or_else(|| CoreError::storage("core: no private scratch parent"))?;
            let scratch = create_startup_scratch(parent)?;
            let probe_path = scratch.join("sqlite");
            let result = probe_sqlite(&files, &probe_path);
            // probe_sqlite can hide cleanup failure when its inspection returns Err.
            // Never remove that residue: it is evidence, not an input for recovery.
            require_startup_absent(&probe_path)?;
            fs::remove_dir(&scratch).map_err(|e| io_error("remove startup scratch", &e))?;
            require_startup_absent(&scratch)?;
            Some(result)
        }
        None => None,
    };
    let sql_missing_or_damaged = matches!(&sql, None | Some(Err(ProbeError::Malformed | ProbeError::Incomplete)));
    let inspected =
        inspect_journal(JournalInput { snapshot: sources[4].bytes.as_deref(), tail: sources[5].bytes.as_deref() });
    let sql_has_history = matches!(
        &sql,
        Some(Ok(probe)) if (1..=4).contains(&probe.schema_version) && probe.mark.is_some_and(|mark| mark.seq > 0)
    );
    let snapshot_inspected =
        if sources[4].bytes.is_some() && matches!(inspected, Err(InspectError::Malformed | InspectError::Incomplete)) {
            // Inspect only the captured snapshot; never repair or reread the tail.
            Some(inspect_journal(JournalInput { snapshot: sources[4].bytes.as_deref(), tail: None }))
        } else {
            None
        };
    validate_startup_capture(&directories, &sources)?;
    let sql = match sql {
        Some(Ok(probe)) => Some(probe),
        Some(Err(ProbeError::Unsupported)) => {
            return Err(CoreError::storage("core: unsupported SQLite startup format"));
        }
        Some(Err(ProbeError::Access)) => return Err(CoreError::storage("core: SQLite startup probe access failed")),
        Some(Err(ProbeError::ResourceLimit)) => {
            return Err(CoreError::storage("core: SQLite startup probe resource limit"));
        }
        // Missing/malformed SQLite is handled separately after typed errors.
        None | Some(Err(ProbeError::Malformed | ProbeError::Incomplete)) => None,
    };
    let inspected = match inspected {
        Ok(probe) => Some(probe),
        Err(InspectError::Unsupported) => return Err(CoreError::storage("core: unsupported journal startup format")),
        Err(InspectError::ResourceLimit) => {
            return Err(CoreError::storage("core: journal startup probe resource limit"));
        }
        Err(InspectError::Malformed | InspectError::Incomplete) => None,
    };
    let snapshot_complete = match snapshot_inspected {
        Some(Ok(_)) => true,
        Some(Err(InspectError::Unsupported)) => {
            return Err(CoreError::storage("core: unsupported journal startup format"));
        }
        Some(Err(InspectError::ResourceLimit)) => {
            return Err(CoreError::storage("core: journal startup probe resource limit"));
        }
        Some(Err(InspectError::Malformed | InspectError::Incomplete)) => {
            return Err(CoreError::unavailable(
                "Невозможно определить актуальные данные библиотеки. Доступные исходные файлы сохранены.",
            ));
        }
        None => false,
    };
    if sql_missing_or_damaged
        && sources[3].bytes.is_some()
        && inspected.as_ref().is_some_and(|probe| probe.mark.seq > 0)
    {
        return Err(CoreError::unavailable(
            "Невозможно определить актуальные данные библиотеки. Доступные исходные файлы сохранены.",
        ));
    }
    if sql_has_history
        && (sources[4].bytes.is_none()
            || snapshot_complete
            || matches!((&sql, &inspected), (Some(sql), Some(inspected)) if sql.mark != Some(inspected.mark)))
    {
        return Err(CoreError::unavailable(
            "Невозможно определить актуальные данные библиотеки. Доступные исходные файлы сохранены.",
        ));
    }
    if let (Some(mut sql), Some(mut inspected)) = (sql, inspected)
        && (1..=4).contains(&sql.schema_version)
        && sql.mark == Some(inspected.mark)
    {
        // Both readers use this canonical representation of all eight domains.
        sql.projection.canonicalize();
        inspected.projection.canonicalize();
        if sql.projection != inspected.projection {
            return Err(CoreError::unavailable(
                "Невозможно определить актуальные данные библиотеки. Доступные исходные файлы сохранены.",
            ));
        }
    }
    Ok(())
}

struct StartupSource {
    path: PathBuf,
    metadata: Option<fs::Metadata>,
    bytes: Option<Vec<u8>>,
}

impl StartupSource {
    fn capture(&mut self) -> Result<(), CoreError> {
        let Some(expected) = &self.metadata else { return Ok(()) };
        let mut options = OpenOptions::new();
        options.read(true);
        // Linux/Android UAPI differs on ARM; values are checked against the
        // platform headers. Do not silently use x86 flags on other targets.
        #[cfg(all(
            any(target_os = "linux", target_os = "android"),
            any(target_arch = "arm", target_arch = "aarch64", target_arch = "x86", target_arch = "x86_64")
        ))]
        {
            use std::os::unix::fs::OpenOptionsExt;
            #[cfg(any(target_arch = "arm", target_arch = "aarch64"))]
            const NOFOLLOW: i32 = 0x8000;
            #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
            const NOFOLLOW: i32 = 0x20000;
            // NOFOLLOW rejects link substitution; NONBLOCK avoids a FIFO hang.
            options.custom_flags(NOFOLLOW | 2048);
        }
        #[cfg(not(all(
            any(target_os = "linux", target_os = "android"),
            any(target_arch = "arm", target_arch = "aarch64", target_arch = "x86", target_arch = "x86_64")
        )))]
        return Err(CoreError::storage("core: safe startup capture is unsupported on this target"));
        let mut file = options.open(&self.path).map_err(|e| io_error("open startup source", &e))?;
        let opened = file.metadata().map_err(|e| io_error("inspect opened startup source", &e))?;
        if !same_startup_file(expected, &opened)? {
            return Err(CoreError::storage("core: startup source changed before capture"));
        }
        let size = usize::try_from(expected.len()).map_err(|_| CoreError::storage("core: startup source too large"))?;
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(size).map_err(|_| CoreError::storage("core: startup capture allocation failed"))?;
        let mut buffer = [0; 16 * 1024];
        loop {
            // At most the validated size plus a single growth-detection byte is read.
            let limit = buffer.len().min(size - bytes.len() + 1);
            let count = file.read(&mut buffer[..limit]).map_err(|e| io_error("read startup source", &e))?;
            if count == 0 {
                break;
            }
            if count > size - bytes.len() {
                return Err(CoreError::storage("core: startup source grew during capture"));
            }
            bytes.extend_from_slice(&buffer[..count]);
        }
        let after = file.metadata().map_err(|e| io_error("inspect captured startup source", &e))?;
        if bytes.len() != size || !same_startup_file(expected, &after)? {
            return Err(CoreError::storage("core: startup source changed during capture"));
        }
        self.bytes = Some(bytes);
        Ok(())
    }
}

fn startup_metadata(path: &Path) -> Result<Option<fs::Metadata>, CoreError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => Ok(Some(metadata)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(io_error("inspect startup source", &error)),
    }
}

fn same_startup_identity(left: &fs::Metadata, right: &fs::Metadata) -> bool {
    if left.file_type() != right.file_type() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if left.dev() != right.dev() || left.ino() != right.ino() {
            return false;
        }
    }
    true
}

fn same_startup_file(left: &fs::Metadata, right: &fs::Metadata) -> Result<bool, CoreError> {
    let left_modified = left.modified().map_err(|e| io_error("read startup modification time", &e))?;
    let right_modified = right.modified().map_err(|e| io_error("read startup modification time", &e))?;
    if !same_startup_identity(left, right) || left.len() != right.len() || left_modified != right_modified {
        return Ok(false);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if left.ctime() != right.ctime() || left.ctime_nsec() != right.ctime_nsec() {
            return Ok(false);
        }
    }
    Ok(true)
}

fn validate_startup_capture(
    directories: &[(PathBuf, Option<fs::Metadata>)],
    sources: &[StartupSource],
) -> Result<(), CoreError> {
    for (path, expected) in directories {
        let actual = startup_metadata(path)?;
        match (expected, &actual) {
            (None, None) => {}
            (Some(left), Some(right)) if same_startup_identity(left, right) => {}
            _ => return Err(CoreError::storage("core: startup directory changed during capture")),
        }
    }
    for source in sources {
        let actual = startup_metadata(&source.path)?;
        match (&source.metadata, &actual) {
            (None, None) => {}
            (Some(left), Some(right)) if same_startup_file(left, right)? => {}
            _ => return Err(CoreError::storage("core: startup source changed during inspection")),
        }
    }
    Ok(())
}

fn create_startup_scratch(parent: &Path) -> Result<PathBuf, CoreError> {
    for _ in 0..16 {
        let path = parent.join(format!(".plinth-startup-{}", DeviceId::new()));
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        match builder.create(&path) {
            Ok(()) => return Ok(path),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(io_error("create private startup scratch", &error)),
        }
    }
    Err(CoreError::storage("core: could not allocate unique startup scratch"))
}

fn require_startup_absent(path: &Path) -> Result<(), CoreError> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(io_error("verify startup scratch cleanup", &error)),
        Ok(_) => Err(CoreError::storage("core: startup scratch cleanup left a residue")),
    }
}

fn io_error(what: &str, error: &io::Error) -> CoreError {
    CoreError::storage(format!("core: {what}: {error}"))
}

fn lock(dir: &Path) -> Result<File, CoreError> {
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join(LOCK))
        .map_err(|e| io_error("open lock", &e))?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(fs::TryLockError::WouldBlock) => Err(CoreError::unavailable("core: the data dir is already open")),
        Err(fs::TryLockError::Error(error)) => Err(io_error("lock", &error)),
    }
}

/// Журнал в каталоге данных; `true` — он начат заново. Снимок, который не
/// читается, не запирает ядро: журнал начинается с пользовательским из базы
/// `db` (`start_over`), а у установки новое имя — иначе копия в папке,
/// записанная до порчи, осталась бы «своей»: восстановление её пропускает, а
/// зеркало перезаписало бы при первом уходе в фон. Новое имя — до замены
/// снимка: обрыв между ними повторит всё, а обратный порядок оставил бы новый
/// журнал со старым именем. Прежнее имя (`device`) журнал запоминает пометкой:
/// копия в папке под этим именем — прежняя, и «Восстановить» данных из неё не
/// берёт (Р9д). Прочее — ошибка как есть: снимок новее приложения, файл не
/// прочесть. Из базы ничего не перенесено (журнал пуст) — рядом с `device` остаётся пометка
/// `restore-pending` (Р9е): вернуть данные может только копия в папке, и экран копии напоминает об
/// этом, пока данные не вернулись или человек не отказался. Перенесено — пометки нет: данные уже
/// в журнале.
fn open_journal(dir: &Path, device: DeviceId, db: &Database) -> Result<(Journal, bool), CoreError> {
    let journal = dir.join(JOURNAL);
    match Journal::open(&journal, device) {
        Ok(opened) => Ok((opened, false)),
        Err(error) => {
            let Some(reason) = damaged_snapshot(&journal)? else { return Err(error) };
            log::warn!("core: the journal snapshot is unreadable, the journal starts over ({reason})");
            let renewed = renew_device(dir)?;
            let carried = start_over(&journal, renewed, db, device)?;
            if carried == 0 {
                mark_restore_pending(dir);
            }
            Ok((Journal::open(&journal, renewed)?, true))
        }
    }
}

/// Пометка `restore-pending`: записана целиком или нет ([`write_durably`]). Подсказка экрану, а не
/// условие работы: не записалась — предупреждение, ядро открывается.
fn mark_restore_pending(dir: &Path) {
    let tmp = dir.join(format!("{RESTORE_PENDING}.tmp"));
    if let Err(error) = write_durably(&tmp, &dir.join(RESTORE_PENDING), b"1") {
        log::warn!("core: the restore-pending mark was not written: {error}");
        let _ = fs::remove_file(&tmp);
    }
}

/// Идентификатор установки; нет его или не читается — новый.
fn device(dir: &Path) -> Result<DeviceId, CoreError> {
    let path = dir.join(DEVICE);
    match fs::read_to_string(&path) {
        Ok(text) => match text.trim().parse() {
            Ok(device) => return Ok(device),
            Err(error) => log::warn!("core: device id is unreadable, making a new one: {error}"),
        },
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(io_error("read device id", &error)),
    }
    renew_device(dir)
}

/// Новый идентификатор установки в файле `device`: временный файл, затем
/// переименование — в любой момент в файле целый идентификатор, а после сбоя
/// питания — тоже: файл и каталог сброшены на диск ([`write_durably`]). Без
/// этого файл мог оказаться пустым, и установка получила бы ещё одно имя, а
/// журнал, начатый заново, остался бы подписан прежним — вместе с пометкой
/// «сменена», по которой узнаются копии в папке.
fn renew_device(dir: &Path) -> Result<DeviceId, CoreError> {
    let path = dir.join(DEVICE);
    let device = DeviceId::new();
    let tmp = dir.join(format!("{DEVICE}.tmp"));
    write_durably(&tmp, &path, device.to_string().as_bytes()).map_err(|e| io_error("write device id", &e))?;
    Ok(device)
}

/// Содержимое `path` целиком или прежнее: запись во временный `tmp`, `fsync`
/// файла, переименование, `fsync` каталога — как снимок журнала (`store.rs`).
fn write_durably(tmp: &Path, path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = File::create(tmp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(tmp, path)?;
    path.parent().map_or(Ok(()), sync_dir)
}

/// Переименование переживёт сбой питания, только если записан и каталог.
#[cfg(unix)]
fn sync_dir(dir: &Path) -> io::Result<()> {
    File::open(dir)?.sync_all()
}

#[cfg(not(unix))]
fn sync_dir(_: &Path) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io::{Seek, SeekFrom, Write};

    use plinth_types::{CoreError, TrackId};

    use super::{Core, DATABASE, DEVICE};
    use crate::testing::Scratch;

    #[test]
    fn a_fresh_core_has_nothing_to_restore() {
        let dir = Scratch::new();

        let core = Core::open(dir.path()).unwrap();

        let report = core.startup_report().unwrap();
        assert!(!report.database_recovered);
        assert!(!report.restored_from_journal);
        for file in [DATABASE, "journal", DEVICE] {
            assert!(dir.0.join(file).exists(), "{file}");
        }
    }

    /// Устройство — эта установка: одно и то же от запуска к запуску.
    #[test]
    fn the_device_is_the_same_on_every_open() {
        let dir = Scratch::new();
        drop(Core::open(dir.path()).unwrap());
        let first = fs::read_to_string(dir.0.join(DEVICE)).unwrap();

        drop(Core::open(dir.path()).unwrap());

        assert_eq!(fs::read_to_string(dir.0.join(DEVICE)).unwrap(), first);
        assert_eq!(first.trim().len(), 36);
    }

    /// Два ядра на одних файлах — два писателя одного журнала. Второе не откроется.
    #[test]
    fn the_same_files_open_once() {
        let dir = Scratch::new();
        let first = Core::open(dir.path()).unwrap();

        let second = Core::open(dir.path());

        assert!(matches!(second, Err(CoreError::Unavailable { .. })));
        drop(first);
        assert!(Core::open(dir.path()).is_ok());
    }

    #[test]
    fn user_data_survives_a_reopen() {
        let dir = Scratch::new();
        let track = TrackId::new();
        Core::open(dir.path()).unwrap().like(track).unwrap();

        let core = Core::open(dir.path()).unwrap();

        assert!(core.user_data(track).unwrap().liked);
        assert!(!core.startup_report().unwrap().restored_from_journal);
    }

    #[test]
    fn deleted_sql_with_remaining_device_and_journal_refuses_twice() {
        let dir = Scratch::new();
        let track = TrackId::new();
        prepare_confirmed_like(&dir, track);
        let device = fs::read(dir.0.join(DEVICE)).unwrap();
        let journal = InputInventory::capture(&dir.0.join("journal")).unwrap();
        for suffix in ["", "-wal", "-shm"] {
            let path = dir.0.join(format!("{DATABASE}{suffix}"));
            match fs::remove_file(&path) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => panic!("cannot prepare deletion of {}: {error}", path.display()),
            }
            assert!(!path.try_exists().unwrap(), "deleted input still exists: {}", path.display());
        }
        assert_eq!(fs::read(dir.0.join(DEVICE)).unwrap(), device);
        assert!(InputInventory::capture(&dir.0.join("journal")).unwrap() == journal);
        println!("fault=delete_sql_wal_shm all_absent=true device_and_journal_unchanged=true");
        assert_refuses_twice_without_changing_inputs(&dir);
    }

    #[test]
    fn corrupted_sql_header_refuses_without_quarantine_or_rebuild_twice() {
        let dir = Scratch::new();
        let track = TrackId::new();
        prepare_confirmed_like(&dir, track);
        let device = fs::read(dir.0.join(DEVICE)).unwrap();
        let journal = InputInventory::capture(&dir.0.join("journal")).unwrap();
        let database = dir.0.join(DATABASE);
        let before = fs::read(&database).unwrap();
        assert!(before.len() >= 4096);
        let mut file = fs::OpenOptions::new().write(true).open(&database).unwrap();
        file.seek(SeekFrom::Start(0)).unwrap();
        file.write_all(&[0xde; 4096]).unwrap();
        drop(file);
        let after = fs::read(&database).unwrap();
        assert_eq!(after.len(), before.len());
        assert_eq!(&after[..4096], &[0xde; 4096]);
        assert_eq!(&after[4096..], &before[4096..]);
        assert_eq!(fs::read(dir.0.join(DEVICE)).unwrap(), device);
        assert!(InputInventory::capture(&dir.0.join("journal")).unwrap() == journal);
        println!(
            "fault=[0,4096)=DE sql_bytes={} unchanged_suffix=true device_and_journal_unchanged=true",
            before.len()
        );
        assert_refuses_twice_without_changing_inputs(&dir);
    }

    /// Паника посреди вызова не оставляет ядро сломанным: следующий вызов
    /// сворачивает журнал, пересобирает проекцию и работает.
    #[test]
    fn a_panic_mid_call_does_not_break_the_core() {
        let dir = Scratch::new();
        let core = Core::open(dir.path()).unwrap();
        let (before, after) = (TrackId::new(), TrackId::new());
        core.like(before).unwrap();

        let result = core.panic_inside_the_lock();
        core.like(after).unwrap();

        assert!(matches!(result, Err(CoreError::Internal { .. })));
        assert!(core.user_data(before).unwrap().liked);
        assert!(core.user_data(after).unwrap().liked);
    }
    #[test]
    fn explicit_rebuild_on_a_separate_healthy_fixture_keeps_the_confirmed_like() {
        let source = Scratch::new();
        let rebuilt = Scratch::new();
        let track = TrackId::new();
        assert_explicit_rebuild_keeps_like(&source, &rebuilt, track);
    }

    #[test]
    fn explicit_rebuild_on_a_separate_clean_database_keeps_the_confirmed_like() {
        let source = Scratch::new();
        let rebuilt = Scratch::new();
        let track = TrackId::new();
        assert_explicit_rebuild_keeps_like(&source, &rebuilt, track);
    }

    fn prepare_confirmed_like(dir: &Scratch, track: TrackId) {
        let core = Core::open(dir.path()).unwrap();
        core.like(track).unwrap();
        assert!(core.user_data(track).unwrap().liked);
        println!("confirmed_like=true track={track}");
        drop(core);
        assert!(!dir.0.join(format!("{DATABASE}-wal")).exists(), "closed fixture must have no WAL");
    }

    fn assert_explicit_rebuild_keeps_like(source: &Scratch, rebuilt: &Scratch, track: TrackId) {
        use plinth_library::db::{Database, IntegrityCheck};
        use plinth_sync::journal::{Journal, rebuild};
        use plinth_types::DeviceId;

        prepare_confirmed_like(source, track);
        let original = InputInventory::capture(&source.0).unwrap();
        original.print("healthy source, before copying");
        fs::create_dir(&rebuilt.0).unwrap();
        fs::copy(source.0.join(DEVICE), rebuilt.0.join(DEVICE)).unwrap();
        copy_test_tree(&source.0.join("journal"), &rebuilt.0.join("journal"));
        let copied = InputInventory::capture(&rebuilt.0).unwrap();
        assert!(!rebuilt.0.join(DATABASE).exists());
        let device: DeviceId = fs::read_to_string(rebuilt.0.join(DEVICE)).unwrap().trim().parse().unwrap();
        let opened = Database::open(&rebuilt.0.join(DATABASE), IntegrityCheck::Skip).unwrap();
        assert!(opened.recovery.is_none(), "a newly created valid database must not be recovered");
        let db = opened.db;
        assert!(!db.user_data(track).unwrap().liked);
        assert_eq!(db.journal_mark().unwrap(), None);
        println!("before_explicit_rebuild recovery=None liked=false mark=None");
        let journal = Journal::open(&rebuilt.0.join("journal"), device).unwrap();
        let mark = journal.mark();
        rebuild(&journal, &db).unwrap();
        assert!(db.user_data(track).unwrap().liked);
        assert_eq!(db.journal_mark().unwrap(), Some(mark));
        println!("after_explicit_rebuild liked=true mark={mark:?}");
        drop(journal);
        drop(db);
        let after = InputInventory::capture(&rebuilt.0).unwrap();
        for (path, entry) in &copied.0 {
            if !path.as_os_str().is_empty() {
                assert!(after.0.get(path) == Some(entry), "copied device/journal changed: {}", path.display());
            }
        }
        for attempt in 1..=2 {
            let core = Core::open(rebuilt.path()).unwrap();
            let report = core.startup_report().unwrap();
            let flags = (report.database_recovered, report.restored_from_journal, report.journal_started_over);
            let liked = core.user_data(track).unwrap().liked;
            println!("ordinary_open #{attempt}: liked={liked} startup_flags={flags:?}");
            assert!(liked);
            assert_eq!(flags, (false, false, false));
            drop(core);
        }
        assert!(InputInventory::capture(&source.0).unwrap() == original, "healthy source bytes changed");
        let reopened = InputInventory::capture(&rebuilt.0).unwrap();
        for (path, entry) in &copied.0 {
            if !path.as_os_str().is_empty() {
                assert!(reopened.0.get(path) == Some(entry), "copied device/journal changed: {}", path.display());
            }
        }
    }

    fn copy_test_tree(source: &std::path::Path, target: &std::path::Path) {
        fs::create_dir(target).unwrap();
        for child in fs::read_dir(source).unwrap() {
            let child = child.unwrap();
            let kind = child.file_type().unwrap();
            let destination = target.join(child.file_name());
            if kind.is_dir() {
                copy_test_tree(&child.path(), &destination);
            } else {
                assert!(kind.is_file(), "healthy fixture contains an unexpected non-file");
                fs::copy(child.path(), destination).unwrap();
            }
        }
    }

    fn assert_refuses_twice_without_changing_inputs(dir: &Scratch) {
        let expected = InputInventory::capture(&dir.0).expect("initial input inventory must be readable");
        expected.print("after fault, before first open");
        const MESSAGE: &str = "Невозможно определить актуальные данные библиотеки. Доступные исходные файлы сохранены.";
        let mut failures = Vec::new();
        for index in 1..=2 {
            let prefix = format!("open #{index}");
            let outcome = match Core::open(dir.path()) {
                Err(CoreError::Unavailable { message }) => {
                    if message != MESSAGE {
                        failures.push(format!("{prefix}: expected refusal message {MESSAGE:?}, actual {message:?}"));
                    }
                    format!("Unavailable({message:?})")
                }
                Err(error) => {
                    failures.push(format!("{prefix}: expected Unavailable, actual {error:?}"));
                    format!("{error:?}")
                }
                Ok(core) => {
                    drop(core);
                    failures.push(format!("{prefix}: expected Unavailable, actual Ok(Core)"));
                    "Ok(Core), closed".to_owned()
                }
            };
            match InputInventory::capture(&dir.0) {
                Ok(actual) => {
                    eprintln!("{prefix}: {outcome}, inventory_exact={}", actual == expected);
                    actual.print(&format!("after {prefix}"));
                    actual.compare(&expected, &prefix, &mut failures);
                }
                Err(error) => {
                    eprintln!("{prefix}: {outcome}, input inventory unreadable: {error}");
                    failures.push(format!("{prefix}: input inventory unreadable: {error}"));
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[derive(PartialEq, Eq)]
    struct InputInventory(std::collections::BTreeMap<std::path::PathBuf, InputEntry>);

    #[derive(PartialEq, Eq)]
    enum InputEntry {
        Directory,
        File(Vec<u8>),
        Symlink(std::path::PathBuf),
        Other(fs::FileType),
    }

    impl InputInventory {
        fn capture(root: &std::path::Path) -> std::io::Result<Self> {
            let mut inventory = Self(std::collections::BTreeMap::new());
            inventory.visit(root, std::path::Path::new(""))?;
            Ok(inventory)
        }

        fn visit(&mut self, root: &std::path::Path, relative: &std::path::Path) -> std::io::Result<()> {
            let path = if relative.as_os_str().is_empty() { root.to_path_buf() } else { root.join(relative) };
            let kind = fs::symlink_metadata(&path)?.file_type();
            // Исключается лишь обычный lock непосредственно в корне.
            if relative == std::path::Path::new("lock") && kind.is_file() {
                return Ok(());
            }
            let entry = if kind.is_symlink() {
                InputEntry::Symlink(fs::read_link(&path)?)
            } else if kind.is_dir() {
                InputEntry::Directory
            } else if kind.is_file() {
                InputEntry::File(fs::read(&path)?)
            } else {
                InputEntry::Other(kind)
            };
            self.0.insert(relative.to_path_buf(), entry);
            if kind.is_dir() {
                for child in fs::read_dir(&path)? {
                    self.visit(root, &relative.join(child?.file_name()))?;
                }
            }
            Ok(())
        }

        fn print(&self, label: &str) {
            println!("inventory {label}:");
            for (path, entry) in &self.0 {
                let description = match entry {
                    InputEntry::Directory => "directory".to_owned(),
                    InputEntry::File(bytes) if path == std::path::Path::new(DATABASE) && bytes.len() >= 64 => {
                        let version = u32::from_be_bytes(bytes[60..64].try_into().unwrap());
                        format!("file bytes={} user_version={version}", bytes.len())
                    }
                    InputEntry::File(bytes) => format!("file bytes={}", bytes.len()),
                    InputEntry::Symlink(target) => format!("symlink target={}", target.display()),
                    InputEntry::Other(kind) => format!("other type={kind:?}"),
                };
                println!("  {}: {description}", path.display());
            }
        }

        fn compare(&self, expected: &Self, prefix: &str, failures: &mut Vec<String>) {
            for (path, entry) in &expected.0 {
                match self.0.get(path) {
                    None => failures.push(format!("{prefix}: missing input {}", path.display())),
                    Some(actual) if actual != entry => {
                        failures.push(format!("{prefix}: input type, bytes or link changed: {}", path.display()));
                    }
                    Some(_) => {}
                }
            }
            for path in self.0.keys() {
                if !expected.0.contains_key(path) {
                    failures.push(format!("{prefix}: unexpected input {}", path.display()));
                }
            }
        }
    }

    #[test]
    fn explicit_device_renewal_writes_a_whole_new_uuid() {
        use crate::r1_4_tests::{Projection, assert_reopens, complete_with_device, seed_neighbors};
        for seeded in [false, true] {
            let dir = Scratch::new();
            let core = Core::open(dir.path()).unwrap();
            core.like(TrackId::new()).unwrap();
            let expected = if seeded { seed_neighbors(&core) } else { Projection::read(&core) };
            drop(core);
            let before = fs::read_to_string(dir.0.join(DEVICE)).unwrap();
            let old = before.trim().parse().unwrap();
            let renewed = super::renew_device(&dir.0).unwrap();
            let after = fs::read_to_string(dir.0.join(DEVICE)).unwrap();
            assert_ne!(after, before);
            assert!(after.trim().parse::<plinth_types::DeviceId>().is_ok(), "{after:?}");
            assert_eq!(after.trim().parse::<plinth_types::DeviceId>().unwrap(), renewed);
            assert!(!dir.0.join(format!("{DEVICE}.tmp")).exists());
            // Renewal was on a healthy closed installation; finish its separate H explicitly.
            let mut journal = plinth_sync::journal::Journal::open(&dir.0.join(super::JOURNAL), old).unwrap();
            journal.compact().unwrap();
            drop(journal);
            let path = dir.0.join(super::JOURNAL).join("snapshot");
            let mut bytes = fs::read(&path).unwrap();
            let last = bytes.len() - 1;
            bytes[last] ^= 0xff;
            fs::write(path, bytes).unwrap();
            assert!(complete_with_device(&dir, old, renewed) > 0);
            assert_reopens(&dir, &expected);
        }
    }
    #[test]
    fn explicit_pending_writer_places_mark_beside_device() {
        use crate::r1_4_tests::{Projection, assert_reopens, ordinary, seed_neighbors};
        for seeded in [false, true] {
            let dir = Scratch::new();
            let core = Core::open(dir.path()).unwrap();
            core.like(TrackId::new()).unwrap();
            let expected = if seeded { seed_neighbors(&core) } else { Projection::read(&core) };
            drop(core);
            for _ in 0..2 {
                super::mark_restore_pending(&dir.0);
                assert_eq!(fs::read(dir.0.join(super::RESTORE_PENDING)).unwrap(), b"1");
                assert!(!dir.0.join(format!("{}.tmp", super::RESTORE_PENDING)).exists());
                assert!(
                    !fs::read_dir(dir.0.join(super::JOURNAL)).unwrap().any(|e| e
                        .unwrap()
                        .file_name()
                        .to_string_lossy()
                        .contains("pending"))
                );
                let core = Core::open(dir.path()).unwrap();
                ordinary(&core);
                assert!(core.restore_pending().unwrap());
                expected.assert_on(&core);
            }
            assert_reopens(&dir, &expected);
        }
    }
    #[test]
    fn pending_writer_failure_keeps_an_open_core_readable() {
        use crate::r1_4_tests::{InputInventory, Projection, assert_reopens, ordinary, seed_neighbors};
        for seeded in [false, true] {
            let dir = Scratch::new();
            let track = TrackId::new();
            let core = Core::open(dir.path()).unwrap();
            core.like(track).unwrap();
            ordinary(&core);
            let expected = if seeded { seed_neighbors(&core) } else { Projection::read(&core) };
            let blocker = dir.0.join(super::RESTORE_PENDING);
            fs::create_dir(&blocker).unwrap();
            fs::create_dir(blocker.join("empty")).unwrap();
            fs::write(blocker.join("kept"), b"blocker").unwrap();
            let inventory = InputInventory::capture(&blocker).unwrap();
            for _ in 0..2 {
                super::mark_restore_pending(&dir.0);
                assert!(!core.restore_pending().unwrap());
                assert!(core.user_data(track).unwrap().liked);
                expected.assert_on(&core);
                ordinary(&core);
                assert_eq!(InputInventory::capture(&blocker).unwrap(), inventory);
                assert!(!dir.0.join(format!("{}.tmp", super::RESTORE_PENDING)).exists());
            }
            drop(core);
            assert_reopens(&dir, &expected);
            assert_eq!(InputInventory::capture(&blocker).unwrap(), inventory);
        }
    }
}
