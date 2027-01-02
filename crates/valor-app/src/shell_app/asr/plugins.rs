use std::{
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Plugin {
    Speech,
    Translation,
}

fn directory() -> io::Result<PathBuf> {
    Ok(directories::BaseDirs::new()
        .ok_or_else(|| io::Error::other("Cannot find the local application data folder."))?
        .data_local_dir()
        .join("Valor/plugins/ai-subtitles"))
}

impl Plugin {
    fn filename(self) -> String {
        let name = match self {
            Self::Speech => "valor-subtitles-asr",
            Self::Translation => "valor-subtitles-translate",
        };
        format!("{name}{}", std::env::consts::EXE_SUFFIX)
    }

    fn variable(self) -> &'static str {
        match self {
            Self::Speech => "VALOR_ASR_PLUGIN",
            Self::Translation => "VALOR_TRANSLATE_PLUGIN",
        }
    }

    pub(super) fn locate(self) -> Option<PathBuf> {
        std::env::var_os(self.variable())
            .map(PathBuf::from)
            .or_else(|| Some(directory().ok()?.join(self.filename())))
            .filter(|path| path.is_absolute() && path.is_file())
    }

    fn identify(path: &Path) -> io::Result<Self> {
        let plugin = [Self::Speech, Self::Translation]
            .into_iter()
            .find(|kind| {
                path.file_name()
                    .is_some_and(|name| name == kind.filename().as_str())
            })
            .ok_or_else(|| {
                io::Error::other(format!(
                    "Choose {} or {}.",
                    Self::Speech.filename(),
                    Self::Translation.filename()
                ))
            })?;
        let metadata = path.symlink_metadata()?;
        if !metadata.is_file() || metadata.len() == 0 {
            return Err(io::Error::other("Select a regular plugin executable."));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if metadata.permissions().mode() & 0o111 == 0 {
                return Err(io::Error::other("The selected file is not executable."));
            }
        }
        Ok(plugin)
    }

    fn install(self, source: &Path, folder: &Path) -> io::Result<()> {
        fs::create_dir_all(folder)?;
        let target = folder.join(self.filename());
        let staged = tempfile::NamedTempFile::new_in(folder)?;
        fs::copy(source, staged.path())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            staged
                .as_file()
                .set_permissions(fs::Permissions::from_mode(0o700))?;
        }
        staged.persist_noclobber(target).map_err(|err| {
            if err.error.kind() == io::ErrorKind::AlreadyExists {
                io::Error::other("That plugin is already installed. The existing file was kept.")
            } else {
                err.error
            }
        })?;
        Ok(())
    }
}

fn choose() -> io::Result<Option<String>> {
    let Some(path) = rfd::FileDialog::new()
        .set_title("Add a Valor subtitle plugin or language pack")
        .pick_file()
    else {
        return Ok(None);
    };
    if path.extension().is_some_and(|ext| ext == "json") {
        valor_ui::skins::vlc::languages::import(&path)?;
        return Ok(Some(
            "Language pack added. Select it in General → Interface language.".into(),
        ));
    }
    let plugin = Plugin::identify(&path)?;
    if std::env::var_os(plugin.variable()).is_some() {
        return Err(io::Error::other(format!(
            "{} overrides this plugin. Clear it before installing.",
            plugin.variable()
        )));
    }
    if rfd::MessageDialog::new()
        .set_title("Install native plugin?")
        .set_description(format!("{}\n\nThis program can run with your account permissions. Only install it if you trust its source. Valor has not verified its publisher.",path.display()))
        .set_level(rfd::MessageLevel::Warning)
        .set_buttons(rfd::MessageButtons::YesNo)
        .show()!=rfd::MessageDialogResult::Yes { return Ok(None); }
    plugin.install(&path, &directory()?)?;
    Ok(Some(format!(
        "{} installed. Language models are installed separately.",
        plugin.filename()
    )))
}

impl super::Captions {
    pub(in crate::shell_app) fn plugin_settings(
        &mut self,
        state: &mut valor_ui::shell_state::ShellState,
    ) {
        if std::mem::take(&mut state.request_plugin) {
            match choose() {
                Ok(Some(message)) => state.notify("Plugin added", message),
                Err(err) => state.notify("Could not add plugin", err.to_string()),
                Ok(None) => {}
            }
            self.plugin = Plugin::Speech.locate();
            self.translator = Plugin::Translation.locate();
        }
        state.subtitle_plugins = [self.plugin.is_some(), self.translator.is_some()];
    }
}

#[test]
fn install_supported_plugins_without_overwriting() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("plugins");
    assert!(Plugin::identify(&dir.path().join("unknown")).is_err());
    for plugin in [Plugin::Speech, Plugin::Translation] {
        let source = dir.path().join(plugin.filename());
        fs::write(&source, b"fixture").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert!(Plugin::identify(&source).is_err());
            fs::set_permissions(&source, fs::Permissions::from_mode(0o700)).unwrap();
        }
        let selected = Plugin::identify(&source).unwrap();
        assert_eq!(selected, plugin);
        selected.install(&source, &folder).unwrap();
        fs::write(&source, b"other").unwrap();
        assert!(selected.install(&source, &folder).is_err());
        assert_eq!(
            fs::read(folder.join(plugin.filename())).unwrap(),
            b"fixture"
        );
    }
}
