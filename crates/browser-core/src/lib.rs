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

pub type ConfigUpdateHook = Arc<dyn Fn(&AppConfig) + Send + Sync + 'static>;
pub type LaunchProfileWindowHook = Arc<dyn Fn(i64) -> bool + Send + Sync + 'static>;

#[derive(Clone)]
pub struct BrowserCore {
    pub paths: BrowserPaths,
    pub config_store: ConfigStore,
    config_cache: Arc<RwLock<AppConfig>>,
    on_config_updated: Arc<RwLock<Option<ConfigUpdateHook>>>,
    on_launch_profile_window: Arc<RwLock<Option<LaunchProfileWindowHook>>>,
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
        let adblock = PrivacyAdblockService::with_cached_filter_path(
            storage.clone(),
            Some(paths.cache_dir.join("updated-blocklist.txt")),
        )?;
        let extensions =
            ExtensionService::new(storage.clone(), paths.clone(), private_sessions.clone());

        let core = Self {
            paths,
            config_store,
            config_cache: Arc::new(RwLock::new(cfg)),
            on_config_updated: Arc::new(RwLock::new(None)),
            on_launch_profile_window: Arc::new(RwLock::new(None)),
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

    pub fn set_on_config_updated_hook(&self, hook: ConfigUpdateHook) {
        let mut guard = self
            .on_config_updated
            .write()
            .unwrap_or_else(|e| e.into_inner());
        *guard = Some(hook);
    }

    pub fn set_on_launch_profile_window_hook(&self, hook: LaunchProfileWindowHook) {
        let mut guard = self
            .on_launch_profile_window
            .write()
            .unwrap_or_else(|e| e.into_inner());
        *guard = Some(hook);
    }

    pub fn launch_profile_window(&self, profile_id: i64) -> bool {
        let hook_opt = self
            .on_launch_profile_window
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        hook_opt.map(|h| h(profile_id)).unwrap_or(false)
    }

    pub fn config(&self) -> AppConfig {
        self.config_cache
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn update_config(&self, next: AppConfig) -> Result<AppConfig, BrowserError> {
        self.config_store.save(&next)?;
        {
            let mut guard = self.config_cache.write().unwrap_or_else(|e| e.into_inner());
            *guard = next.clone();
        }
        let hook_opt = self
            .on_config_updated
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if let Some(hook) = hook_opt {
            hook(&next);
        }
        Ok(next)
    }

    pub fn shutdown(&self) {
        self.storage.shutdown();
    }
}
