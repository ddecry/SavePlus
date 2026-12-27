//! Núcleo do app: acha, guarda e restaura saves, sem depender da tela.

/// Nome do app. Para trocar, basta mudar o arquivo `assets/name.txt`, que o empacotamento também lê.
pub const NOME: &str = include_str!("../../assets/name.txt");

pub mod updates;
pub mod database;
pub mod library;
pub mod paths;
pub mod covers;
pub mod uploads;
pub mod catalog;
pub mod vault;
pub mod config;
pub mod backups;
pub mod detection;
pub mod discord;
pub mod emulators;
pub mod cloud_space;
pub mod discovery;
pub mod launcher;
pub mod cloud;
pub mod processes;
pub mod activity_log;
pub mod windows_registry;
pub mod bug_report;
pub mod translations;
pub mod migration;
pub mod watcher;
