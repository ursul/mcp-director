use glob::Pattern;
use tracing::{debug, warn};

pub struct AccessControl {
    whitelist: Vec<Pattern>,
    blacklist: Vec<Pattern>,
}

impl AccessControl {
    pub fn new(whitelist: Vec<String>, blacklist: Vec<String>) -> Self {
        let whitelist = whitelist
            .into_iter()
            .filter_map(|s| match Pattern::new(&s) {
                Ok(pattern) => Some(pattern),
                Err(err) => {
                    warn!("Invalid ACL whitelist pattern '{}': {}", s, err);
                    None
                }
            })
            .collect();
        let blacklist = blacklist
            .into_iter()
            .filter_map(|s| match Pattern::new(&s) {
                Ok(pattern) => Some(pattern),
                Err(err) => {
                    warn!("Invalid ACL blacklist pattern '{}': {}", s, err);
                    None
                }
            })
            .collect();

        Self {
            whitelist,
            blacklist,
        }
    }

    pub fn is_allowed(&self, name: &str) -> bool {
        // If the blacklist is not empty and the name matches any pattern, deny
        for pattern in &self.blacklist {
            if pattern.matches(name) {
                debug!("ACL: Blacklisted tool call: {}", name);
                return false;
            }
        }

        // If the whitelist is empty or contains "*", allow everything (unless in the blacklist)
        if self.whitelist.is_empty() {
            return true;
        }

        // If the whitelist is not empty, the name must match at least one pattern
        for pattern in &self.whitelist {
            if pattern.matches(name) {
                return true;
            }
        }

        debug!("ACL: Tool call not in whitelist: {}", name);
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ===================
    // Empty ACL Tests
    // ===================

    #[test]
    fn test_acl_empty() {
        let acl = AccessControl::new(vec![], vec![]);
        assert!(acl.is_allowed("any_tool"));
    }

    #[test]
    fn test_empty_acl_allows_everything() {
        let acl = AccessControl::new(vec![], vec![]);
        assert!(acl.is_allowed("tool1"));
        assert!(acl.is_allowed("namespace/tool2"));
        assert!(acl.is_allowed("a/b/c/d"));
        assert!(acl.is_allowed(""));
    }

    // ===================
    // Whitelist Only Tests
    // ===================

    #[test]
    fn test_acl_whitelist() {
        let acl = AccessControl::new(vec!["fs/*".to_string(), "git/commit".to_string()], vec![]);
        assert!(acl.is_allowed("fs/read"));
        assert!(acl.is_allowed("git/commit"));
        assert!(!acl.is_allowed("git/push"));
        assert!(!acl.is_allowed("other"));
    }

    #[test]
    fn test_whitelist_exact_match() {
        let acl = AccessControl::new(vec!["specific-tool".to_string()], vec![]);
        assert!(acl.is_allowed("specific-tool"));
        assert!(!acl.is_allowed("specific-tool-extra"));
        assert!(!acl.is_allowed("other"));
    }

    #[test]
    fn test_whitelist_wildcard_all() {
        let acl = AccessControl::new(vec!["*".to_string()], vec![]);
        assert!(acl.is_allowed("anything"));
        assert!(acl.is_allowed("namespace/tool"));
        assert!(acl.is_allowed(""));
    }

    #[test]
    fn test_whitelist_multiple_patterns() {
        let acl = AccessControl::new(
            vec![
                "fs/*".to_string(),
                "git/*".to_string(),
                "docker/*".to_string(),
            ],
            vec![],
        );
        assert!(acl.is_allowed("fs/read"));
        assert!(acl.is_allowed("git/commit"));
        assert!(acl.is_allowed("docker/build"));
        assert!(!acl.is_allowed("npm/install"));
    }

    // ===================
    // Blacklist Only Tests
    // ===================

    #[test]
    fn test_acl_blacklist() {
        let acl = AccessControl::new(
            vec!["*".to_string()],
            vec!["fs/delete".to_string(), "secret/*".to_string()],
        );
        assert!(acl.is_allowed("fs/read"));
        assert!(!acl.is_allowed("fs/delete"));
        assert!(!acl.is_allowed("secret/key"));
    }

    #[test]
    fn test_blacklist_takes_priority() {
        // Even with * whitelist, blacklist should deny
        let acl = AccessControl::new(
            vec!["*".to_string()],
            vec!["dangerous/*".to_string()],
        );
        assert!(acl.is_allowed("safe/tool"));
        assert!(!acl.is_allowed("dangerous/tool"));
    }

    #[test]
    fn test_blacklist_exact_match() {
        let acl = AccessControl::new(
            vec!["*".to_string()],
            vec!["blocked-tool".to_string()],
        );
        assert!(!acl.is_allowed("blocked-tool"));
        assert!(acl.is_allowed("blocked-tool-extra"));
        assert!(acl.is_allowed("other"));
    }

    // ===================
    // Combined Whitelist/Blacklist Tests
    // ===================

    #[test]
    fn test_acl_combined() {
        let acl = AccessControl::new(vec!["fs/*".to_string()], vec!["fs/write".to_string()]);
        assert!(acl.is_allowed("fs/read"));
        assert!(!acl.is_allowed("fs/write"));
        assert!(!acl.is_allowed("git/log"));
    }

    #[test]
    fn test_blacklist_overrides_whitelist() {
        let acl = AccessControl::new(
            vec!["admin/*".to_string()],
            vec!["admin/delete".to_string()],
        );
        assert!(acl.is_allowed("admin/read"));
        assert!(acl.is_allowed("admin/create"));
        assert!(!acl.is_allowed("admin/delete"));
    }

    #[test]
    fn test_complex_acl() {
        let acl = AccessControl::new(
            vec![
                "fs/*".to_string(),
                "git/*".to_string(),
                "npm/install".to_string(),
            ],
            vec![
                "fs/delete".to_string(),
                "git/push".to_string(),
                "git/force-*".to_string(),
            ],
        );

        // Allowed
        assert!(acl.is_allowed("fs/read"));
        assert!(acl.is_allowed("fs/write"));
        assert!(acl.is_allowed("git/commit"));
        assert!(acl.is_allowed("npm/install"));

        // Denied by blacklist
        assert!(!acl.is_allowed("fs/delete"));
        assert!(!acl.is_allowed("git/push"));
        assert!(!acl.is_allowed("git/force-push"));

        // Not in whitelist
        assert!(!acl.is_allowed("npm/publish"));
        assert!(!acl.is_allowed("docker/build"));
    }

    // ===================
    // Invalid Pattern Tests
    // ===================

    #[test]
    fn test_invalid_whitelist_pattern_ignored() {
        // Invalid patterns should be skipped, not cause errors
        let acl = AccessControl::new(
            vec!["[invalid".to_string(), "valid/*".to_string()],
            vec![],
        );
        // The invalid pattern is ignored, valid pattern works
        assert!(acl.is_allowed("valid/tool"));
        assert!(!acl.is_allowed("other/tool"));
    }

    #[test]
    fn test_invalid_blacklist_pattern_ignored() {
        let acl = AccessControl::new(
            vec!["*".to_string()],
            vec!["[invalid".to_string(), "blocked/*".to_string()],
        );
        // The invalid pattern is ignored, valid pattern works
        assert!(!acl.is_allowed("blocked/tool"));
        assert!(acl.is_allowed("other/tool"));
    }

    // ===================
    // Edge Cases
    // ===================

    #[test]
    fn test_empty_name() {
        let acl = AccessControl::new(vec!["*".to_string()], vec![]);
        assert!(acl.is_allowed(""));
    }

    #[test]
    fn test_special_characters_in_name() {
        let acl = AccessControl::new(vec!["tool-with-dashes".to_string()], vec![]);
        assert!(acl.is_allowed("tool-with-dashes"));
    }

    #[test]
    fn test_question_mark_wildcard() {
        let acl = AccessControl::new(vec!["tool?".to_string()], vec![]);
        assert!(acl.is_allowed("tool1"));
        assert!(acl.is_allowed("toolA"));
        assert!(!acl.is_allowed("tool12"));
        assert!(!acl.is_allowed("tool"));
    }

    #[test]
    fn test_character_class() {
        let acl = AccessControl::new(vec!["fs/[rw]*".to_string()], vec![]);
        assert!(acl.is_allowed("fs/read"));
        assert!(acl.is_allowed("fs/write"));
        assert!(!acl.is_allowed("fs/delete"));
    }

    #[test]
    fn test_nested_paths() {
        let acl = AccessControl::new(vec!["a/b/*".to_string()], vec![]);
        assert!(acl.is_allowed("a/b/c"));
        assert!(acl.is_allowed("a/b/c/d")); // * matches multiple chars but not /
        assert!(!acl.is_allowed("a/c/d"));
    }

    #[test]
    fn test_double_star_pattern() {
        let acl = AccessControl::new(vec!["a/**".to_string()], vec![]);
        assert!(acl.is_allowed("a/b"));
        assert!(acl.is_allowed("a/b/c"));
        assert!(acl.is_allowed("a/b/c/d"));
    }

    // ===================
    // Concurrent Access Tests
    // ===================

    #[test]
    fn test_concurrent_access() {
        use std::sync::Arc;
        use std::thread;

        let acl = Arc::new(AccessControl::new(
            vec!["allowed/*".to_string()],
            vec!["allowed/blocked".to_string()],
        ));

        let mut handles = vec![];
        for _ in 0..10 {
            let acl_clone = acl.clone();
            handles.push(thread::spawn(move || {
                for _ in 0..100 {
                    assert!(acl_clone.is_allowed("allowed/tool"));
                    assert!(!acl_clone.is_allowed("allowed/blocked"));
                    assert!(!acl_clone.is_allowed("denied/tool"));
                }
            }));
        }

        for h in handles {
            h.join().unwrap();
        }
    }
}
