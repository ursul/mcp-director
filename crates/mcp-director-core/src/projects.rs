use mcp_director_config::schema::ProjectConfig;
use parking_lot::RwLock;
use std::collections::HashMap;

pub struct ProjectManager {
    projects: RwLock<HashMap<String, ProjectConfig>>,
}

impl ProjectManager {
    pub fn new(projects: HashMap<String, ProjectConfig>) -> Self {
        Self {
            projects: RwLock::new(projects),
        }
    }

    pub fn update_configs(&self, projects: HashMap<String, ProjectConfig>) {
        let mut p = self.projects.write();
        *p = projects;
    }

    pub fn get_project_config(&self, name: &str) -> Option<ProjectConfig> {
        self.projects.read().get(name).cloned()
    }

    pub fn list_projects(&self) -> Vec<String> {
        self.projects.read().keys().cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ===================
    // Constructor Tests
    // ===================

    #[test]
    fn test_new_empty() {
        let pm = ProjectManager::new(HashMap::new());
        assert!(pm.list_projects().is_empty());
    }

    #[test]
    fn test_new_with_single_project() {
        let mut projects = HashMap::new();
        projects.insert(
            "p1".to_string(),
            ProjectConfig {
                servers: vec!["s1".to_string(), "s2".to_string()],
                overrides: HashMap::new(),
            },
        );

        let pm = ProjectManager::new(projects);
        assert!(pm.get_project_config("p1").is_some());
    }

    #[test]
    fn test_new_with_multiple_projects() {
        let mut projects = HashMap::new();
        projects.insert("project-a".to_string(), ProjectConfig::default());
        projects.insert("project-b".to_string(), ProjectConfig::default());
        projects.insert("project-c".to_string(), ProjectConfig::default());

        let pm = ProjectManager::new(projects);
        assert_eq!(pm.list_projects().len(), 3);
    }

    // ===================
    // get_project_config Tests
    // ===================

    #[test]
    fn test_get_project_config_existing() {
        let mut projects = HashMap::new();
        let config = ProjectConfig {
            servers: vec!["server1".to_string()],
            overrides: HashMap::new(),
        };
        projects.insert("my-project".to_string(), config.clone());

        let pm = ProjectManager::new(projects);
        let retrieved = pm.get_project_config("my-project").unwrap();

        assert_eq!(retrieved.servers, vec!["server1"]);
    }

    #[test]
    fn test_get_project_config_nonexistent() {
        let pm = ProjectManager::new(HashMap::new());
        assert!(pm.get_project_config("nonexistent").is_none());
    }

    #[test]
    fn test_get_project_config_case_sensitive() {
        let mut projects = HashMap::new();
        projects.insert("MyProject".to_string(), ProjectConfig::default());

        let pm = ProjectManager::new(projects);

        assert!(pm.get_project_config("MyProject").is_some());
        assert!(pm.get_project_config("myproject").is_none());
        assert!(pm.get_project_config("MYPROJECT").is_none());
    }

    #[test]
    fn test_get_project_config_returns_clone() {
        let mut projects = HashMap::new();
        projects.insert("p1".to_string(), ProjectConfig::default());

        let pm = ProjectManager::new(projects);
        let config1 = pm.get_project_config("p1");
        let config2 = pm.get_project_config("p1");

        // Both should be Some and equal
        assert!(config1.is_some());
        assert!(config2.is_some());
    }

    // ===================
    // list_projects Tests
    // ===================

    #[test]
    fn test_list_projects_empty() {
        let pm = ProjectManager::new(HashMap::new());
        assert!(pm.list_projects().is_empty());
    }

    #[test]
    fn test_list_projects_single() {
        let mut projects = HashMap::new();
        projects.insert("only-project".to_string(), ProjectConfig::default());

        let pm = ProjectManager::new(projects);
        let list = pm.list_projects();

        assert_eq!(list.len(), 1);
        assert!(list.contains(&"only-project".to_string()));
    }

    #[test]
    fn test_list_projects_multiple() {
        let mut projects = HashMap::new();
        projects.insert("alpha".to_string(), ProjectConfig::default());
        projects.insert("beta".to_string(), ProjectConfig::default());
        projects.insert("gamma".to_string(), ProjectConfig::default());

        let pm = ProjectManager::new(projects);
        let list = pm.list_projects();

        assert_eq!(list.len(), 3);
        assert!(list.contains(&"alpha".to_string()));
        assert!(list.contains(&"beta".to_string()));
        assert!(list.contains(&"gamma".to_string()));
    }

    // ===================
    // update_configs Tests
    // ===================

    #[test]
    fn test_update_configs_replace_all() {
        let mut initial = HashMap::new();
        initial.insert("old-project".to_string(), ProjectConfig::default());

        let pm = ProjectManager::new(initial);
        assert!(pm.get_project_config("old-project").is_some());

        let mut new_projects = HashMap::new();
        new_projects.insert("new-project".to_string(), ProjectConfig::default());

        pm.update_configs(new_projects);

        assert!(pm.get_project_config("old-project").is_none());
        assert!(pm.get_project_config("new-project").is_some());
    }

    #[test]
    fn test_update_configs_to_empty() {
        let mut projects = HashMap::new();
        projects.insert("p1".to_string(), ProjectConfig::default());

        let pm = ProjectManager::new(projects);
        assert_eq!(pm.list_projects().len(), 1);

        pm.update_configs(HashMap::new());
        assert!(pm.list_projects().is_empty());
    }

    #[test]
    fn test_update_configs_from_empty() {
        let pm = ProjectManager::new(HashMap::new());
        assert!(pm.list_projects().is_empty());

        let mut projects = HashMap::new();
        projects.insert("new-p".to_string(), ProjectConfig::default());

        pm.update_configs(projects);
        assert_eq!(pm.list_projects().len(), 1);
    }

    #[test]
    fn test_update_configs_multiple_times() {
        let pm = ProjectManager::new(HashMap::new());

        for i in 0..5 {
            let mut projects = HashMap::new();
            projects.insert(format!("project-{}", i), ProjectConfig::default());
            pm.update_configs(projects);

            assert_eq!(pm.list_projects().len(), 1);
            assert!(pm.get_project_config(&format!("project-{}", i)).is_some());
        }
    }

    // ===================
    // Special Characters Tests
    // ===================

    #[test]
    fn test_project_name_with_special_chars() {
        let mut projects = HashMap::new();
        projects.insert("project-with-dashes".to_string(), ProjectConfig::default());
        projects.insert("project_with_underscores".to_string(), ProjectConfig::default());
        projects.insert("project.with.dots".to_string(), ProjectConfig::default());

        let pm = ProjectManager::new(projects);

        assert!(pm.get_project_config("project-with-dashes").is_some());
        assert!(pm.get_project_config("project_with_underscores").is_some());
        assert!(pm.get_project_config("project.with.dots").is_some());
    }

    #[test]
    fn test_project_name_unicode() {
        let mut projects = HashMap::new();
        projects.insert("проект".to_string(), ProjectConfig::default());
        projects.insert("项目".to_string(), ProjectConfig::default());

        let pm = ProjectManager::new(projects);

        assert!(pm.get_project_config("проект").is_some());
        assert!(pm.get_project_config("项目").is_some());
    }

    // ===================
    // Concurrent Access Tests
    // ===================

    #[test]
    fn test_concurrent_reads() {
        use std::sync::Arc;
        use std::thread;

        let mut projects = HashMap::new();
        projects.insert("shared".to_string(), ProjectConfig::default());

        let pm = Arc::new(ProjectManager::new(projects));
        let mut handles = vec![];

        for _ in 0..10 {
            let pm_clone = pm.clone();
            handles.push(thread::spawn(move || {
                for _ in 0..100 {
                    let _ = pm_clone.get_project_config("shared");
                    let _ = pm_clone.list_projects();
                }
            }));
        }

        for handle in handles {
            handle.join().unwrap();
        }
    }

    #[test]
    fn test_concurrent_read_write() {
        use std::sync::Arc;
        use std::thread;

        let pm = Arc::new(ProjectManager::new(HashMap::new()));
        let mut handles = vec![];

        // Writers
        for i in 0..5 {
            let pm_clone = pm.clone();
            handles.push(thread::spawn(move || {
                let mut projects = HashMap::new();
                projects.insert(format!("project-{}", i), ProjectConfig::default());
                pm_clone.update_configs(projects);
            }));
        }

        // Readers
        for _ in 0..5 {
            let pm_clone = pm.clone();
            handles.push(thread::spawn(move || {
                for _ in 0..10 {
                    let _ = pm_clone.list_projects();
                }
            }));
        }

        for handle in handles {
            handle.join().unwrap();
        }
    }

    // ===================
    // ProjectConfig Content Tests
    // ===================

    #[test]
    fn test_project_config_with_servers() {
        let mut projects = HashMap::new();
        let config = ProjectConfig {
            servers: vec!["srv1".to_string(), "srv2".to_string(), "srv3".to_string()],
            overrides: HashMap::new(),
        };
        projects.insert("multi-server".to_string(), config);

        let pm = ProjectManager::new(projects);
        let retrieved = pm.get_project_config("multi-server").unwrap();

        assert_eq!(retrieved.servers.len(), 3);
        assert!(retrieved.servers.contains(&"srv1".to_string()));
        assert!(retrieved.servers.contains(&"srv2".to_string()));
        assert!(retrieved.servers.contains(&"srv3".to_string()));
    }

    #[test]
    fn test_project_config_with_overrides() {
        use mcp_director_config::schema::ServerOverride;

        let mut projects = HashMap::new();
        let mut overrides = HashMap::new();
        let mut env = HashMap::new();
        env.insert("VAR1".to_string(), "value1".to_string());

        overrides.insert(
            "server1".to_string(),
            ServerOverride {
                env: Some(env),
                args: Some(vec!["--flag".to_string()]),
            },
        );

        let config = ProjectConfig {
            servers: vec!["server1".to_string()],
            overrides,
        };
        projects.insert("with-overrides".to_string(), config);

        let pm = ProjectManager::new(projects);
        let retrieved = pm.get_project_config("with-overrides").unwrap();

        assert!(retrieved.overrides.contains_key("server1"));
        let server_override = retrieved.overrides.get("server1").unwrap();
        assert!(server_override.env.is_some());
        assert!(server_override.args.is_some());
    }
}
