use crate::acl::AccessControl;
use chrono::{Datelike, Local, Timelike};
use mcp_director_config::schema::ProfileConfig;
use parking_lot::{Mutex, RwLock};
use std::collections::HashMap;
use std::sync::Arc;

pub struct ClientProfile {
    pub name: String,
    pub acl: AccessControl,
    pub config: ProfileConfig,
    rate_limit_state: Mutex<HashMap<String, Vec<chrono::DateTime<Local>>>>,
}

impl ClientProfile {
    pub fn new(name: String, config: ProfileConfig) -> Self {
        let acl = AccessControl::new(
            config.tools_whitelist.clone(),
            config.tools_blacklist.clone(),
        );
        Self {
            name,
            acl,
            config,
            rate_limit_state: Mutex::new(HashMap::new()),
        }
    }

    pub fn is_allowed(&self, tool_name: &str) -> bool {
        // 1. Check ACL
        if !self.acl.is_allowed(tool_name) {
            return false;
        }

        // 2. Time restrictions
        if let Some(restriction) = &self.config.time_restriction {
            if restriction.start_hour > 23 || restriction.end_hour > 23 {
                return false;
            }

            let now = Local::now();
            if !restriction.allowed_days.is_empty() {
                let weekday = now.weekday().number_from_monday() as u8;
                if !restriction.allowed_days.contains(&weekday) {
                    return false;
                }
            }

            if restriction.start_hour != restriction.end_hour {
                let current_hour = now.hour() as u8;
                let in_range = if restriction.start_hour < restriction.end_hour {
                    current_hour >= restriction.start_hour && current_hour < restriction.end_hour
                } else {
                    current_hour >= restriction.start_hour || current_hour < restriction.end_hour
                };
                if !in_range {
                    return false;
                }
            } else {
                // start == end means no time window restriction.
            }
        }

        // 3. Rate limiting (simple implementation)
        if let Some(rl) = &self.config.rate_limit {
            let mut state = self.rate_limit_state.lock();
            let now = Local::now();
            let minute_ago = now - chrono::Duration::try_minutes(1).unwrap();

            let attempts = state.entry("global".to_string()).or_default();
            attempts.retain(|&t| t > minute_ago);

            if attempts.len() >= rl.requests_per_minute as usize {
                return false;
            }
            attempts.push(now);
        }

        true
    }
}

pub struct ProfileManager {
    profiles: RwLock<HashMap<String, Arc<ClientProfile>>>,
}

impl ProfileManager {
    pub fn new(configs: HashMap<String, ProfileConfig>) -> Self {
        let mut profiles: HashMap<String, Arc<ClientProfile>> = HashMap::new();
        for (name, config) in configs {
            profiles.insert(name.clone(), Arc::new(ClientProfile::new(name, config)));
        }
        Self {
            profiles: RwLock::new(profiles),
        }
    }

    pub fn update_configs(&self, configs: HashMap<String, ProfileConfig>) {
        let mut profiles: HashMap<String, Arc<ClientProfile>> = HashMap::new();
        for (name, config) in configs {
            profiles.insert(name.clone(), Arc::new(ClientProfile::new(name, config)));
        }
        let mut p = self.profiles.write();
        *p = profiles;
    }

    pub fn get_profile(&self, name: &str) -> Option<Arc<ClientProfile>> {
        self.profiles.read().get(name).cloned()
    }

    pub fn list_profiles(&self) -> Vec<String> {
        self.profiles.read().keys().cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcp_director_config::schema::RateLimitConfig;

    #[test]
    fn test_profile_rate_limiting() {
        let config = ProfileConfig {
            tools_whitelist: vec!["*".to_string()],
            tools_blacklist: vec![],
            log_requests: false,
            rate_limit: Some(RateLimitConfig {
                requests_per_minute: 2,
            }),
            time_restriction: None,
            auth: None,
            allowed_projects: vec![],
            allow_all_servers: true,
        };

        let profile = ClientProfile::new("test".to_string(), config);

        assert!(profile.is_allowed("t1"));
        assert!(profile.is_allowed("t2"));
        assert!(!profile.is_allowed("t3")); // Limit exceeded
    }

    #[test]
    fn test_profile_manager() {
        let mut configs = HashMap::new();
        configs.insert(
            "p1".to_string(),
            ProfileConfig {
                tools_whitelist: vec!["*".to_string()],
                tools_blacklist: vec![],
                log_requests: false,
                rate_limit: None,
                time_restriction: None,
                auth: None,
                allowed_projects: vec![],
                allow_all_servers: true,
            },
        );

        let pm = ProfileManager::new(configs);
        assert!(pm.get_profile("p1").is_some());
        assert!(pm.get_profile("nonexistent").is_none());
        assert_eq!(pm.list_profiles(), vec!["p1"]);
    }

    #[test]
    fn test_profile_manager_update() {
        let pm = ProfileManager::new(HashMap::new());
        let mut configs = HashMap::new();
        configs.insert(
            "p2".to_string(),
            ProfileConfig {
                tools_whitelist: vec![],
                tools_blacklist: vec![],
                log_requests: false,
                rate_limit: None,
                time_restriction: None,
                auth: None,
                allowed_projects: vec![],
                allow_all_servers: true,
            },
        );
        pm.update_configs(configs);
        assert!(pm.get_profile("p2").is_some());
    }

    #[test]
    fn test_profile_time_restriction_allows_current_window() {
        let today = Local::now().weekday().number_from_monday() as u8;
        let config = ProfileConfig {
            tools_whitelist: vec!["*".to_string()],
            tools_blacklist: vec![],
            log_requests: false,
            rate_limit: None,
            time_restriction: Some(mcp_director_config::schema::TimeRestrictionConfig {
                allowed_days: vec![today],
                start_hour: 0,
                end_hour: 0,
            }),
            auth: None,
            allowed_projects: vec![],
            allow_all_servers: true,
        };

        let profile = ClientProfile::new("test".to_string(), config);
        assert!(profile.is_allowed("any_tool"));
    }

    #[test]
    fn test_profile_time_restriction_denies_wrong_day() {
        let today = Local::now().weekday().number_from_monday() as u8;
        let other_day = if today == 7 { 1 } else { today + 1 };
        let config = ProfileConfig {
            tools_whitelist: vec!["*".to_string()],
            tools_blacklist: vec![],
            log_requests: false,
            rate_limit: None,
            time_restriction: Some(mcp_director_config::schema::TimeRestrictionConfig {
                allowed_days: vec![other_day],
                start_hour: 0,
                end_hour: 0,
            }),
            auth: None,
            allowed_projects: vec![],
            allow_all_servers: true,
        };

        let profile = ClientProfile::new("test".to_string(), config);
        assert!(!profile.is_allowed("any_tool"));
    }

    #[test]
    fn test_profile_time_restriction_denies_outside_hours() {
        let now = Local::now();
        let today = now.weekday().number_from_monday() as u8;
        let current_hour = now.hour() as u8;
        let start_hour = (current_hour + 1) % 24;
        let end_hour = (current_hour + 2) % 24;

        let config = ProfileConfig {
            tools_whitelist: vec!["*".to_string()],
            tools_blacklist: vec![],
            log_requests: false,
            rate_limit: None,
            time_restriction: Some(mcp_director_config::schema::TimeRestrictionConfig {
                allowed_days: vec![today],
                start_hour,
                end_hour,
            }),
            auth: None,
            allowed_projects: vec![],
            allow_all_servers: true,
        };

        let profile = ClientProfile::new("test".to_string(), config);
        assert!(!profile.is_allowed("any_tool"));
    }

    #[test]
    fn test_profile_acl_denies_blacklisted_tool() {
        let config = ProfileConfig {
            tools_whitelist: vec!["*".to_string()],
            tools_blacklist: vec!["secret".to_string()],
            log_requests: false,
            rate_limit: None,
            time_restriction: None,
            auth: None,
            allowed_projects: vec![],
            allow_all_servers: true,
        };

        let profile = ClientProfile::new("test".to_string(), config);
        assert!(!profile.is_allowed("secret"));
    }

    #[test]
    fn test_profile_time_restriction_invalid_hours() {
        let config = ProfileConfig {
            tools_whitelist: vec!["*".to_string()],
            tools_blacklist: vec![],
            log_requests: false,
            rate_limit: None,
            time_restriction: Some(mcp_director_config::schema::TimeRestrictionConfig {
                allowed_days: vec![],
                start_hour: 24,
                end_hour: 1,
            }),
            auth: None,
            allowed_projects: vec![],
            allow_all_servers: true,
        };

        let profile = ClientProfile::new("test".to_string(), config);
        assert!(!profile.is_allowed("any_tool"));
    }

    #[test]
    fn test_profile_time_restriction_wraparound_range() {
        let now = Local::now();
        let today = now.weekday().number_from_monday() as u8;
        let current_hour = now.hour() as u8;
        let start_hour = (current_hour + 1) % 24;
        let end_hour = current_hour;

        let config = ProfileConfig {
            tools_whitelist: vec!["*".to_string()],
            tools_blacklist: vec![],
            log_requests: false,
            rate_limit: None,
            time_restriction: Some(mcp_director_config::schema::TimeRestrictionConfig {
                allowed_days: vec![today],
                start_hour,
                end_hour,
            }),
            auth: None,
            allowed_projects: vec![],
            allow_all_servers: true,
        };

        let profile = ClientProfile::new("test".to_string(), config);
        assert!(!profile.is_allowed("any_tool"));
    }
}
