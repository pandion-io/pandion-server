//! Startup settings: environment variables (`PANDION_*`) plus a minimal CLI.
//!
//! Precedence: CLI > environment > defaults. Values are validated through
//! [`pandion_core::Limits`] before the server starts.

use std::ffi::OsString;
use std::fmt;
use std::net::SocketAddr;
use std::path::PathBuf;

use pandion_core::config::ConfigError;
use pandion_core::{Limits, MemoryProfile};

/// Environment variable prefix owned by Pandion.
pub const ENV_PREFIX: &str = "PANDION_";

/// Fully validated server settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    pub listen: SocketAddr,
    pub data_dir: PathBuf,
    /// `None` means development mode: no deployment profile is enforced.
    pub memory_profile: Option<MemoryProfile>,
    pub log_filter: LogFilter,
    pub limits: Limits,
}

/// Coarse log level; the full filter syntax arrives with the logging crate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LogFilter {
    Trace,
    Debug,
    #[default]
    Info,
    Warn,
    Error,
}

impl LogFilter {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            LogFilter::Trace => "trace",
            LogFilter::Debug => "debug",
            LogFilter::Info => "info",
            LogFilter::Warn => "warn",
            LogFilter::Error => "error",
        }
    }

    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "trace" => Some(LogFilter::Trace),
            "debug" => Some(LogFilter::Debug),
            "info" => Some(LogFilter::Info),
            "warn" => Some(LogFilter::Warn),
            "error" => Some(LogFilter::Error),
            _ => None,
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            listen: SocketAddr::from(([127, 0, 0, 1], 8080)),
            data_dir: PathBuf::from("pandion-data"),
            memory_profile: Some(MemoryProfile::Standard),
            log_filter: LogFilter::Info,
            limits: Limits::standard(),
        }
    }
}

/// What the process should do after parsing arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Run(Settings),
    Help,
    Version,
}

/// Invalid startup configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingsError {
    Invalid {
        key: String,
        value: String,
        expected: &'static str,
    },
    MissingValue {
        flag: &'static str,
    },
    UnknownArgument {
        argument: String,
    },
    Limits(ConfigError),
}

impl fmt::Display for SettingsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SettingsError::Invalid {
                key,
                value,
                expected,
            } => {
                write!(f, "invalid {key} = {value:?}; expected {expected}")
            }
            SettingsError::MissingValue { flag } => write!(f, "{flag} requires a value"),
            SettingsError::UnknownArgument { argument } => {
                write!(f, "unknown argument {argument:?}; try --help")
            }
            SettingsError::Limits(error) => write!(f, "invalid limits: {error}"),
        }
    }
}

impl std::error::Error for SettingsError {}

impl Settings {
    /// Read `PANDION_*` environment variables.
    pub fn from_env() -> Result<Self, SettingsError> {
        Self::from_vars(std::env::vars_os())
    }

    /// Testable environment parser.
    pub fn from_vars<I>(vars: I) -> Result<Self, SettingsError>
    where
        I: IntoIterator<Item = (OsString, OsString)>,
    {
        let mut settings = Settings::default();
        for (key, value) in vars {
            let Some(key) = key.to_str() else {
                continue;
            };
            let Some(name) = key.strip_prefix(ENV_PREFIX) else {
                continue;
            };
            let value = value.to_str().ok_or_else(|| SettingsError::Invalid {
                key: key.to_owned(),
                value: value.to_string_lossy().into_owned(),
                expected: "UTF-8",
            })?;
            settings.apply_env(name, value, key)?;
        }
        Ok(settings)
    }

    fn apply_env(&mut self, name: &str, value: &str, key: &str) -> Result<(), SettingsError> {
        match name {
            "LISTEN" => self.listen = parse_listen(value, key)?,
            "DATA_DIR" => self.data_dir = PathBuf::from(value),
            "MEMORY_PROFILE" => self.set_memory_profile(parse_profile(value, key)?),
            "LOG" => {
                self.log_filter =
                    LogFilter::from_name(value).ok_or_else(|| SettingsError::Invalid {
                        key: key.to_owned(),
                        value: value.to_string(),
                        expected: "trace|debug|info|warn|error",
                    })?;
            }
            _ => {}
        }
        Ok(())
    }

    /// Set the deployment profile and its matching default limits.
    fn set_memory_profile(&mut self, profile: Option<MemoryProfile>) {
        self.memory_profile = profile;
        self.limits = match profile {
            Some(profile) => Limits::for_profile(profile),
            None => Limits::standard(),
        };
    }

    /// Validate the final settings after CLI overrides.
    pub fn validate(&self) -> Result<(), SettingsError> {
        let profile = self.memory_profile.unwrap_or(MemoryProfile::Standard);
        self.limits
            .validate(profile)
            .map_err(SettingsError::Limits)?;
        if self.data_dir.as_os_str().is_empty() {
            return Err(SettingsError::Invalid {
                key: "data_dir".to_owned(),
                value: String::new(),
                expected: "a non-empty path",
            });
        }
        Ok(())
    }
}

/// Parse process arguments (including the program name) into a [`Command`].
///
/// Environment variables are read first; CLI flags override them.
pub fn parse_args<I>(args: I) -> Result<Command, SettingsError>
where
    I: IntoIterator<Item = OsString>,
{
    parse_args_with(Settings::from_env()?, args)
}

/// Parse arguments on top of already-loaded settings (testable, no env access).
pub fn parse_args_with<I>(mut settings: Settings, args: I) -> Result<Command, SettingsError>
where
    I: IntoIterator<Item = OsString>,
{
    let mut args = args.into_iter();
    let _program = args.next();

    while let Some(argument) = args.next() {
        let text = argument
            .to_str()
            .ok_or_else(|| SettingsError::UnknownArgument {
                argument: argument.to_string_lossy().into_owned(),
            })?;
        match text {
            "--help" | "-h" => return Ok(Command::Help),
            "--version" | "-V" => return Ok(Command::Version),
            "--listen" => {
                let value = next_value(&mut args, "--listen")?;
                settings.listen = parse_listen(&value, "--listen")?;
            }
            "--data-dir" => {
                settings.data_dir = PathBuf::from(next_os_value(&mut args, "--data-dir")?);
            }
            "--memory-profile" => {
                let value = next_value(&mut args, "--memory-profile")?;
                settings.set_memory_profile(parse_profile(&value, "--memory-profile")?);
            }
            "--log" => {
                let value = next_value(&mut args, "--log")?;
                settings.log_filter =
                    LogFilter::from_name(&value).ok_or_else(|| SettingsError::Invalid {
                        key: "--log".to_owned(),
                        value,
                        expected: "trace|debug|info|warn|error",
                    })?;
            }
            other => {
                return Err(SettingsError::UnknownArgument {
                    argument: other.to_string(),
                });
            }
        }
    }

    settings.validate()?;
    Ok(Command::Run(settings))
}

/// Human-readable usage text.
#[must_use]
pub const fn help_text() -> &'static str {
    "pandion-server [OPTIONS]\n\
     \n\
     Options:\n\
     \x20 --listen <ADDR>           Listen address (default 127.0.0.1:8080)\n\
     \x20 --data-dir <PATH>         Data directory (default pandion-data)\n\
     \x20 --memory-profile <NAME>   standard|small|dev (default standard)\n\
     \x20 --log <LEVEL>             trace|debug|info|warn|error (default info)\n\
     \x20 -h, --help               Print help\n\
     \x20 -V, --version            Print version\n\
     \n\
     Environment (PANDION_*): LISTEN, DATA_DIR, MEMORY_PROFILE, LOG"
}

fn next_value(
    args: &mut impl Iterator<Item = OsString>,
    flag: &'static str,
) -> Result<String, SettingsError> {
    args.next()
        .ok_or(SettingsError::MissingValue { flag })?
        .into_string()
        .map_err(|value| SettingsError::Invalid {
            key: flag.to_owned(),
            value: value.to_string_lossy().into_owned(),
            expected: "UTF-8",
        })
}

fn next_os_value(
    args: &mut impl Iterator<Item = OsString>,
    flag: &'static str,
) -> Result<OsString, SettingsError> {
    args.next().ok_or(SettingsError::MissingValue { flag })
}

fn parse_listen(value: &str, key: &str) -> Result<SocketAddr, SettingsError> {
    value.parse().map_err(|_| SettingsError::Invalid {
        key: key.to_owned(),
        value: value.to_string(),
        expected: "IP:PORT (e.g. 127.0.0.1:8080)",
    })
}

fn parse_profile(value: &str, key: &str) -> Result<Option<MemoryProfile>, SettingsError> {
    if value == "dev" {
        return Ok(None);
    }
    MemoryProfile::from_name(value)
        .map(Some)
        .ok_or_else(|| SettingsError::Invalid {
            key: key.to_owned(),
            value: value.to_string(),
            expected: "standard|small|dev",
        })
}

/// Helper so `?` can convert a [`ConfigError`] into [`SettingsError`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConfigReasonError(pub ConfigError);

#[cfg(test)]
mod tests {
    use super::*;

    fn vars(pairs: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
        pairs
            .iter()
            .map(|(key, value)| (OsString::from(*key), OsString::from(*value)))
            .collect()
    }

    fn args(list: &[&str]) -> Vec<OsString> {
        std::iter::once("pandion-server")
            .chain(list.iter().copied())
            .map(OsString::from)
            .collect()
    }

    #[test]
    fn defaults_are_valid() {
        let settings = Settings::default();
        assert_eq!(settings.validate(), Ok(()));
        assert_eq!(settings.memory_profile, Some(MemoryProfile::Standard));
        assert_eq!(settings.listen.port(), 8080);
    }

    #[test]
    fn env_vars_are_applied() {
        let settings = Settings::from_vars(vars(&[
            ("PANDION_LISTEN", "0.0.0.0:4318"),
            ("PANDION_DATA_DIR", "/tmp/pandion"),
            ("PANDION_MEMORY_PROFILE", "small"),
            ("PANDION_LOG", "debug"),
            ("UNRELATED", "ignored"),
        ]))
        .expect("settings");
        assert_eq!(settings.listen.port(), 4318);
        assert_eq!(settings.data_dir, PathBuf::from("/tmp/pandion"));
        assert_eq!(settings.memory_profile, Some(MemoryProfile::Small));
        assert_eq!(settings.log_filter, LogFilter::Debug);
    }

    #[test]
    fn dev_profile_disables_enforcement() {
        let settings =
            Settings::from_vars(vars(&[("PANDION_MEMORY_PROFILE", "dev")])).expect("settings");
        assert_eq!(settings.memory_profile, None);
        assert_eq!(settings.validate(), Ok(()));
    }

    #[test]
    fn invalid_env_values_are_rejected() {
        let error =
            Settings::from_vars(vars(&[("PANDION_LISTEN", "nope")])).expect_err("must reject");
        assert!(matches!(error, SettingsError::Invalid { .. }));

        let error = Settings::from_vars(vars(&[("PANDION_MEMORY_PROFILE", "huge")]))
            .expect_err("must reject");
        assert!(matches!(error, SettingsError::Invalid { .. }));

        let error =
            Settings::from_vars(vars(&[("PANDION_LOG", "verbose")])).expect_err("must reject");
        assert!(matches!(error, SettingsError::Invalid { .. }));
    }

    #[test]
    fn cli_overrides_settings() {
        let command = parse_args_with(
            Settings::default(),
            args(&["--listen", "127.0.0.1:9999", "--memory-profile", "small"]),
        )
        .expect("parse");
        match command {
            Command::Run(settings) => {
                assert_eq!(settings.listen.port(), 9999);
                assert_eq!(settings.memory_profile, Some(MemoryProfile::Small));
            }
            other => panic!("expected run, got {other:?}"),
        }
    }

    #[test]
    fn help_and_version_short_circuit() {
        assert_eq!(
            parse_args_with(Settings::default(), args(&["--help"])),
            Ok(Command::Help)
        );
        assert_eq!(
            parse_args_with(Settings::default(), args(&["-V"])),
            Ok(Command::Version)
        );
    }

    #[test]
    fn unknown_argument_is_rejected() {
        let error =
            parse_args_with(Settings::default(), args(&["--nope"])).expect_err("must reject");
        assert!(matches!(error, SettingsError::UnknownArgument { .. }));
    }

    #[test]
    fn missing_value_is_rejected() {
        let error =
            parse_args_with(Settings::default(), args(&["--listen"])).expect_err("must reject");
        assert_eq!(error, SettingsError::MissingValue { flag: "--listen" });
    }
}
