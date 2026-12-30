//! Read-only, fd-anchored capture of an existing private returned PLNJ root.

use std::sync::Arc;

use plinth_types::CoreError;

use crate::{ReturnedJournalPreview, ReturnedJournalSummary, panic};

#[derive(uniffi::Object)]
pub struct ReturnedJournalCapture {
    root: String,
    preview: Arc<ReturnedJournalPreview>,
}

#[uniffi::export]
impl ReturnedJournalCapture {
    #[uniffi::constructor]
    pub fn inspect(data_dir: String) -> Result<Arc<Self>, CoreError> {
        panic::guard(|| {
            let mut capture = filesystem::Capture::read(&data_dir)?;
            let preview = ReturnedJournalPreview::inspect(capture.take_input()?)?;
            capture.validate()?;
            Ok(Arc::new(Self { root: data_dir, preview }))
        })
    }

    pub fn summary(&self) -> Result<ReturnedJournalSummary, CoreError> {
        panic::guard(|| self.preview.summary())
    }

    pub fn recheck(&self) -> Result<bool, CoreError> {
        panic::guard(|| {
            // Every attempt resolves the original root afresh, including alias
            // checks. No retained descriptor can conceal a disappeared source.
            let mut capture = filesystem::Capture::read(&self.root)?;
            let equal = self.preview.recheck(capture.take_input()?)?;
            capture.validate()?;
            Ok(equal)
        })
    }
}

#[cfg(all(
    any(target_os = "linux", target_os = "android"),
    any(target_arch = "arm", target_arch = "aarch64", target_arch = "x86", target_arch = "x86_64")
))]
mod filesystem {
    use std::fs::{self, File, Metadata, OpenOptions};
    use std::io::Read;
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    use std::path::{Component, Path, PathBuf};

    use plinth_types::CoreError;

    use crate::{ReturnedJournalFile, ReturnedJournalInput};

    const MAX_BYTES: u64 = 256 * 1024 * 1024;
    const MAX_STRING_BYTES: usize = 4096;
    // Linux UAPI and NDK bionic asm/fcntl.h: ARM overrides the two
    // asm-generic flags; O_PATH and O_NONBLOCK are shared across these ABIs.
    const PATH: i32 = 0o10000000;
    const NONBLOCK: i32 = 0o4000;
    #[cfg(any(target_arch = "arm", target_arch = "aarch64"))]
    const DIRECTORY: i32 = 0o40000;
    #[cfg(any(target_arch = "arm", target_arch = "aarch64"))]
    const NOFOLLOW: i32 = 0o100000;
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    const DIRECTORY: i32 = 0o200000;
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    const NOFOLLOW: i32 = 0o400000;

    struct Anchor {
        file: File,
        metadata: Metadata,
        edge: Option<(usize, String)>,
        alias: bool,
    }

    impl Anchor {
        fn path(&self) -> PathBuf {
            PathBuf::from(format!("/proc/self/fd/{}", self.file.as_raw_fd()))
        }

        fn child(&self, name: &str) -> PathBuf {
            self.path().join(name)
        }
    }

    struct Source {
        name: &'static str,
        metadata: Metadata,
        file: Option<File>,
    }

    pub(super) struct Capture {
        anchors: Vec<Anchor>,
        root: usize,
        journal: usize,
        sources: Vec<Source>,
        input: Option<ReturnedJournalInput>,
    }

    impl Capture {
        pub(super) fn read(root: &str) -> Result<Self, CoreError> {
            // Inspect the original spelling, before Path::components removes
            // dots/repeated separators. Bound both source_id and fd count.
            if root.len() > MAX_STRING_BYTES
                || !root.starts_with('/')
                || root.contains('\0')
                || root.split('/').any(|part| part == "..")
            {
                return Err(refuse("invalid private root"));
            }
            let expected = metadata(Path::new("/"))?;
            let file = open_directory(Path::new("/"))?;
            let opened = file.metadata().map_err(io_error)?;
            if !expected.is_dir() || !same_identity(&expected, &opened) {
                return Err(refuse("root directory changed"));
            }
            let mut capture = Self {
                anchors: vec![Anchor { file, metadata: expected, edge: None, alias: false }],
                root: 0,
                journal: 0,
                sources: Vec::new(),
                input: None,
            };
            #[cfg(target_os = "android")]
            let effective = capture.android_path(root)?;
            #[cfg(not(target_os = "android"))]
            let effective = root;
            // Keep each parent alive until after strict preview inspection.
            let mut parent = 0;
            for component in Path::new(&effective).components() {
                if let Component::Normal(name) = component {
                    let name = name.to_str().ok_or_else(|| refuse("non-UTF-8 component"))?;
                    parent = capture.add_directory(parent, name)?;
                }
            }
            capture.root = parent;
            let journal_metadata = capture.root_inventory()?;
            capture.journal = capture.add_directory(capture.root, "journal")?;
            if !same_metadata(&journal_metadata, &capture.anchors[capture.journal].metadata) {
                return Err(refuse("journal changed before open"));
            }
            capture.sources = capture.journal_inventory()?;
            let mut total = 0_u64;
            let mut strings = root.len();
            for source in &capture.sources {
                total = total.checked_add(source.metadata.len()).ok_or_else(|| refuse("size overflow"))?;
                strings = strings.checked_add(source.name.len()).ok_or_else(|| refuse("name overflow"))?;
                if source.metadata.len() > MAX_BYTES || total > MAX_BYTES || strings > MAX_STRING_BYTES {
                    return Err(refuse("capture resource limit exceeded"));
                }
            }
            // The complete shape and every size have passed before opening
            // any payload or reserving its bytes.
            let mut files = Vec::new();
            for source in &mut capture.sources {
                let path = capture.anchors[capture.journal].child(source.name);
                let mut file =
                    OpenOptions::new().read(true).custom_flags(NOFOLLOW | NONBLOCK).open(path).map_err(io_error)?;
                verify_source(&source.metadata, &file.metadata().map_err(io_error)?)?;
                let size = usize::try_from(source.metadata.len()).map_err(|_| refuse("file too large"))?;
                let mut content = Vec::new();
                content.try_reserve_exact(size).map_err(|_| refuse("payload allocation failed"))?;
                let mut buffer = [0; 16 * 1024];
                loop {
                    let limit = buffer.len().min(size - content.len() + 1);
                    let count = file.read(&mut buffer[..limit]).map_err(io_error)?;
                    if count == 0 {
                        break;
                    }
                    if count > size - content.len() {
                        return Err(refuse("source grew during capture"));
                    }
                    content.extend_from_slice(&buffer[..count]);
                }
                if content.len() != size {
                    return Err(refuse("short source read"));
                }
                verify_source(&source.metadata, &file.metadata().map_err(io_error)?)?;
                source.file = Some(file);
                files.push(ReturnedJournalFile { name: source.name.to_owned(), content });
            }
            capture.input = Some(ReturnedJournalInput { source_id: root.to_owned(), files });
            capture.validate()?;
            Ok(capture)
        }

        pub(super) fn take_input(&mut self) -> Result<ReturnedJournalInput, CoreError> {
            self.input.take().ok_or_else(|| refuse("capture already consumed"))
        }

        fn add_directory(&mut self, parent: usize, name: &str) -> Result<usize, CoreError> {
            let path = self.anchors[parent].child(name);
            let expected = metadata(&path)?;
            if !expected.is_dir() {
                return Err(refuse("path component is not an ordinary directory"));
            }
            let file = open_directory(&path)?;
            let opened = file.metadata().map_err(io_error)?;
            if !opened.is_dir() || !same_identity(&expected, &opened) {
                return Err(refuse("path component changed before open"));
            }
            let index = self.anchors.len();
            self.anchors.push(Anchor { file, metadata: expected, edge: Some((parent, name.to_owned())), alias: false });
            Ok(index)
        }

        // Only these two bounded inventories enumerate directories. Every
        // iterator must reach EOF; unknown/duplicate names fail immediately.
        fn root_inventory(&self) -> Result<Metadata, CoreError> {
            let root = &self.anchors[self.root];
            let mut found = None;
            for entry in fs::read_dir(root.path()).map_err(io_error)? {
                let entry = entry.map_err(io_error)?;
                if entry.file_name() != "journal" || found.is_some() {
                    return Err(refuse("unexpected private root entry"));
                }
                let actual = metadata(&root.child("journal"))?;
                if !actual.is_dir() {
                    return Err(refuse("journal is not an ordinary directory"));
                }
                found = Some(actual);
            }
            found.ok_or_else(|| refuse("journal is missing"))
        }

        fn journal_inventory(&self) -> Result<Vec<Source>, CoreError> {
            let journal = &self.anchors[self.journal];
            let mut snapshot = None;
            let mut tail = None;
            for entry in fs::read_dir(journal.path()).map_err(io_error)? {
                let entry = entry.map_err(io_error)?;
                let name = entry.file_name();
                let (name, slot) = match name.to_str() {
                    Some("snapshot") => ("snapshot", &mut snapshot),
                    Some("tail") => ("tail", &mut tail),
                    _ => return Err(refuse("unexpected journal entry")),
                };
                if slot.is_some() {
                    return Err(refuse("duplicate journal entry"));
                }
                let actual = metadata(&journal.child(name))?;
                if !actual.is_file() || actual.nlink() != 1 {
                    return Err(refuse("journal source is not an owned ordinary file"));
                }
                *slot = Some(Source { name, metadata: actual, file: None });
            }
            let snapshot = snapshot.ok_or_else(|| refuse("snapshot is missing"))?;
            let mut sources = vec![snapshot];
            if let Some(tail) = tail {
                sources.push(tail);
            }
            Ok(sources)
        }

        pub(super) fn validate(&self) -> Result<(), CoreError> {
            for (index, anchor) in self.anchors.iter().enumerate() {
                let opened = anchor.file.metadata().map_err(io_error)?;
                let named = match &anchor.edge {
                    Some((parent, name)) => metadata(&self.anchors[*parent].child(name))?,
                    None => metadata(Path::new("/"))?,
                };
                let stable = if index == self.root || index == self.journal || anchor.alias {
                    same_metadata(&anchor.metadata, &opened) && same_metadata(&anchor.metadata, &named)
                } else {
                    same_identity(&anchor.metadata, &opened) && same_identity(&anchor.metadata, &named)
                };
                if !stable {
                    return Err(refuse("directory chain changed during capture"));
                }
                if anchor.alias {
                    let (parent, name) = anchor.edge.as_ref().ok_or_else(|| refuse("alias has no parent"))?;
                    if fs::read_link(self.anchors[*parent].child(name)).map_err(io_error)? != Path::new("/data/data") {
                        return Err(refuse("Android alias changed"));
                    }
                }
            }
            let journal = self.root_inventory()?;
            if !same_metadata(&self.anchors[self.journal].metadata, &journal) {
                return Err(refuse("journal directory changed"));
            }
            let actual = self.journal_inventory()?;
            if actual.len() != self.sources.len() {
                return Err(refuse("journal membership changed"));
            }
            for (source, named) in self.sources.iter().zip(&actual) {
                if source.name != named.name {
                    return Err(refuse("journal membership changed"));
                }
                verify_source(&source.metadata, &named.metadata)?;
                let file = source.file.as_ref().ok_or_else(|| refuse("source descriptor missing"))?;
                verify_source(&source.metadata, &file.metadata().map_err(io_error)?)?;
            }
            // Enumeration itself may race: recheck directory metadata after
            // reaching EOF, including the parent/name edges and held fds.
            for index in [self.root, self.journal] {
                let anchor = &self.anchors[index];
                if !same_metadata(&anchor.metadata, &anchor.file.metadata().map_err(io_error)?) {
                    return Err(refuse("directory changed during inventory"));
                }
                let named = match &anchor.edge {
                    Some((parent, name)) => metadata(&self.anchors[*parent].child(name))?,
                    None => metadata(Path::new("/"))?,
                };
                if !same_metadata(&anchor.metadata, &named) {
                    return Err(refuse("directory edge changed during inventory"));
                }
            }
            Ok(())
        }

        #[cfg(target_os = "android")]
        fn android_path(&mut self, root: &str) -> Result<String, CoreError> {
            let Some(package) = root.strip_prefix("/data/user/0/").and_then(|path| path.strip_suffix("/files/core"))
            else {
                return Ok(root.to_owned());
            };
            if package.is_empty() || package == "." || package == ".." || package.contains('/') {
                return Ok(root.to_owned());
            }
            let data = self.add_directory(0, "data")?;
            let user = self.add_directory(data, "user")?;
            let path = self.anchors[user].child("0");
            let expected = metadata(&path)?;
            if !expected.file_type().is_symlink() {
                return Ok(root.to_owned());
            }
            let file = OpenOptions::new().read(true).custom_flags(PATH | NOFOLLOW).open(&path).map_err(io_error)?;
            if !same_metadata(&expected, &file.metadata().map_err(io_error)?)
                || fs::read_link(&path).map_err(io_error)? != Path::new("/data/data")
                || !same_metadata(&expected, &metadata(&path)?)
            {
                return Err(refuse("untrusted Android alias"));
            }
            self.anchors.push(Anchor { file, metadata: expected, edge: Some((user, "0".to_owned())), alias: true });
            Ok(format!("/data/data/{package}/files/core"))
        }
    }

    fn metadata(path: &Path) -> Result<Metadata, CoreError> {
        fs::symlink_metadata(path).map_err(io_error)
    }

    fn open_directory(path: &Path) -> Result<File, CoreError> {
        OpenOptions::new().read(true).custom_flags(PATH | NOFOLLOW | DIRECTORY).open(path).map_err(io_error)
    }

    fn same_identity(left: &Metadata, right: &Metadata) -> bool {
        left.file_type() == right.file_type() && left.dev() == right.dev() && left.ino() == right.ino()
    }

    fn same_metadata(left: &Metadata, right: &Metadata) -> bool {
        same_identity(left, right)
            && left.nlink() == right.nlink()
            && left.len() == right.len()
            && left.mtime() == right.mtime()
            && left.mtime_nsec() == right.mtime_nsec()
            && left.ctime() == right.ctime()
            && left.ctime_nsec() == right.ctime_nsec()
    }

    fn verify_source(expected: &Metadata, actual: &Metadata) -> Result<(), CoreError> {
        if actual.is_file() && actual.nlink() == 1 && same_metadata(expected, actual) {
            Ok(())
        } else {
            Err(refuse("journal source changed during capture"))
        }
    }

    fn refuse(message: &str) -> CoreError {
        CoreError::storage(format!("returned journal capture: {message}"))
    }

    fn io_error(error: std::io::Error) -> CoreError {
        CoreError::storage(format!("returned journal capture: {error}"))
    }
}

#[cfg(not(all(
    any(target_os = "linux", target_os = "android"),
    any(target_arch = "arm", target_arch = "aarch64", target_arch = "x86", target_arch = "x86_64")
)))]
mod filesystem {
    use plinth_types::CoreError;

    use crate::ReturnedJournalInput;

    pub(super) struct Capture;

    impl Capture {
        pub(super) fn read(_: &str) -> Result<Self, CoreError> {
            Err(CoreError::storage("safe returned journal capture is unsupported on this target"))
        }

        pub(super) fn take_input(&mut self) -> Result<ReturnedJournalInput, CoreError> {
            Err(CoreError::storage("safe returned journal capture is unsupported on this target"))
        }

        pub(super) fn validate(&self) -> Result<(), CoreError> {
            Err(CoreError::storage("safe returned journal capture is unsupported on this target"))
        }
    }
}
