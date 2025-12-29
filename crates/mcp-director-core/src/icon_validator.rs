use mcp_director_protocol::aggregated::Icon;
use url::Url;

const ALLOWED_MIME_TYPES: &[&str] = &[
    "image/png",
    "image/jpeg",
    "image/jpg",
    "image/svg+xml",
    "image/webp",
];

const UNSAFE_SCHEMES: &[&str] = &["javascript", "file", "ftp", "ws", "wss"];
const MAX_DATA_URI_BYTES: usize = 512 * 1024;

pub struct IconValidator;

impl IconValidator {
    pub fn validate(icon: &Icon) -> Result<(), String> {
        let url = Url::parse(&icon.src).map_err(|e| format!("Invalid icon URI: {}", e))?;
        let scheme = url.scheme();

        if UNSAFE_SCHEMES.contains(&scheme) {
            return Err(format!("Unsafe icon scheme: {}", scheme));
        }

        if scheme != "https" && scheme != "data" {
            return Err(format!(
                "Icon must use https or data URI, got: {}",
                scheme
            ));
        }

        if let Some(mime) = &icon.mime_type {
            if !ALLOWED_MIME_TYPES.contains(&mime.as_str()) {
                return Err(format!("Unsupported MIME type: {}", mime));
            }
        }

        if scheme == "data" {
            let raw = icon.src.as_str();
            let (meta, data) = raw
                .split_once(',')
                .ok_or_else(|| "Invalid data URI".to_string())?;
            let meta = meta.strip_prefix("data:").unwrap_or(meta);
            let data_mime = meta.split(';').next().unwrap_or("").trim();
            if data_mime.is_empty() {
                return Err("Data URI must include a MIME type".to_string());
            }
            if !ALLOWED_MIME_TYPES.contains(&data_mime) {
                return Err(format!("Unsupported data URI MIME type: {}", data_mime));
            }
            if let Some(mime) = &icon.mime_type {
                if mime != data_mime {
                    return Err(format!(
                        "Data URI MIME type does not match icon metadata: {}",
                        mime
                    ));
                }
            }
            let is_base64 = meta.ends_with(";base64");
            let approx_len = if is_base64 {
                data.len().saturating_mul(3) / 4
            } else {
                data.len()
            };
            if approx_len > MAX_DATA_URI_BYTES {
                return Err(format!(
                    "Data URI exceeds {} bytes",
                    MAX_DATA_URI_BYTES
                ));
            }
        }

        Ok(())
    }

    pub fn validate_all(icons: &[Icon]) -> Result<(), String> {
        for icon in icons {
            Self::validate(icon)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_validate_https_icon() {
        let icon = Icon {
            src: "https://example.com/icon.png".to_string(),
            mime_type: Some("image/png".to_string()),
            sizes: None,
            theme: None,
        };
        assert!(IconValidator::validate(&icon).is_ok());
    }

    #[test]
    fn test_validate_data_icon() {
        let icon = Icon {
            src: "data:image/png;base64,AAA=".to_string(),
            mime_type: Some("image/png".to_string()),
            sizes: None,
            theme: None,
        };
        assert!(IconValidator::validate(&icon).is_ok());
    }

    #[test]
    fn test_validate_invalid_scheme() {
        let icon = Icon {
            src: "javascript:alert(1)".to_string(),
            mime_type: None,
            sizes: None,
            theme: None,
        };
        assert!(IconValidator::validate(&icon).is_err());
    }

    #[test]
    fn test_validate_invalid_data_uri_missing_comma() {
        let icon = Icon {
            src: "data:image/png;base64AAA=".to_string(),
            mime_type: Some("image/png".to_string()),
            sizes: None,
            theme: None,
        };
        assert!(IconValidator::validate(&icon).is_err());
    }

    #[test]
    fn test_validate_data_uri_too_large() {
        let data = "a".repeat(MAX_DATA_URI_BYTES + 1);
        let icon = Icon {
            src: format!("data:image/png,{}", data),
            mime_type: Some("image/png".to_string()),
            sizes: None,
            theme: None,
        };
        assert!(IconValidator::validate(&icon).is_err());
    }

    #[test]
    fn test_validate_invalid_data_uri_mime() {
        let icon = Icon {
            src: "data:text/html,<script>alert(1)</script>".to_string(),
            mime_type: None,
            sizes: None,
            theme: None,
        };
        assert!(IconValidator::validate(&icon).is_err());
    }

    #[test]
    fn test_validate_invalid_https_url() {
        let icon = Icon {
            src: "https://".to_string(),
            mime_type: Some("image/png".to_string()),
            sizes: None,
            theme: None,
        };
        assert!(IconValidator::validate(&icon).is_err());
    }
}
