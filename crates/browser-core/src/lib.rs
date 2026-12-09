// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist

pub mod adblock;
pub mod bookmarks;
pub mod downloads;
pub mod extensions;
pub mod history;
pub mod navigation_policy;
pub mod permissions;
pub mod private_session;
pub mod profiles;
pub mod resource;
pub mod tabs;

use crate::adblock::PrivacyAdblockService;
use crate::bookmarks::BookmarkService;
use crate::downloads::DownloadService;
use crate::extensions::ExtensionService;
use crate::history::HistoryService;
use crate::permissions::PermissionService;
use crate::private_session::PrivateSessionManager;
use crate::profiles::{ProfileRecord, ProfileService};
use crate::tabs::TabSessionService;
use browser_common::config::{AppConfig, ConfigStore};
use browser_common::error::BrowserError;
use browser_common::paths::BrowserPaths;
use browser_storage::StorageWorker;
use std::sync::{Arc, RwLock};

#[derive(Clone)]
pub struct BrowserCore {
    pub paths: BrowserPaths,
    pub config_store: ConfigStore,
    config_cache: Arc<RwLock<AppConfig>>,
    pub storage: StorageWorker,
    pub profiles: ProfileService,
    pub private_sessions: PrivateSessionManager,
    pub tabs: TabSessionService,
    pub bookmarks: BookmarkService,
    pub history: HistoryService,
    pub downloads: DownloadService,
    pub permissions: PermissionService,
    pub adblock: PrivacyAdblockService,
    pub extensions: ExtensionService,
}

impl BrowserCore {
    pub fn initialize(paths: BrowserPaths) -> Result<(Self, ProfileRecord), BrowserError> {
        paths.ensure_layout()?;
        let config_store = ConfigStore::new(paths.config_file.clone());
        let cfg = config_store.load_or_init()?;
        let storage = StorageWorker::spawn(&paths.database_file)?;
        let profiles = ProfileService::new(storage.clone(), paths.clone());
        let default_profile = profiles.ensure_default_profile()?;
        let active_profile = match profiles.get_by_slug(&cfg.default_profile)? {
            Some(p) => p,
            None => default_profile,
        };
        let private_sessions = PrivateSessionManager::default();
        let tabs = TabSessionService::new(storage.clone(), private_sessions.clone());
        let bookmarks = BookmarkService::new(storage.clone());
        let history = HistoryService::new(storage.clone());
        let downloads = DownloadService::new(storage.clone(), private_sessions.clone());
        let permissions = PermissionService::new(storage.clone(), private_sessions.clone());
        let adblock = PrivacyAdblockService::new(storage.clone())?;
        let extensions =
            ExtensionService::new(storage.clone(), paths.clone(), private_sessions.clone());

        let core = Self {
            paths,
            config_store,
            config_cache: Arc::new(RwLock::new(cfg)),
            storage,
            profiles,
            private_sessions,
            tabs,
            bookmarks,
            history,
            downloads,
            permissions,
            adblock,
            extensions,
        };
        Ok((core, active_profile))
    }

    pub fn config(&self) -> AppConfig {
        self.config_cache
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn update_config(&self, next: AppConfig) -> Result<AppConfig, BrowserError> {
        self.config_store.save(&next)?;
        let mut guard = self.config_cache.write().unwrap_or_else(|e| e.into_inner());
        *guard = next.clone();
        Ok(next)
    }

    pub fn shutdown(&self) {
        self.storage.shutdown();
    }
}
