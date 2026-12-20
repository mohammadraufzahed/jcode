//! Embedded upstream BioArc defaults.
pub fn get(path: &str) -> Option<&'static str> {
    match path {
        "apps/IIS-client.yaml" => Some(include_str!("../bioarc-defaults/apps/IIS-client.yaml")),
        "apps/biolink-client.yaml" => {
            Some(include_str!("../bioarc-defaults/apps/biolink-client.yaml"))
        }
        "apps/biowork-client.yaml" => {
            Some(include_str!("../bioarc-defaults/apps/biowork-client.yaml"))
        }
        "apps/calendar-client.yaml" => {
            Some(include_str!("../bioarc-defaults/apps/calendar-client.yaml"))
        }
        "apps/clickhouse-client.yaml" => Some(include_str!(
            "../bioarc-defaults/apps/clickhouse-client.yaml"
        )),
        "apps/employee-health-client.yaml" => Some(include_str!(
            "../bioarc-defaults/apps/employee-health-client.yaml"
        )),
        "apps/lab-client.yaml" => Some(include_str!("../bioarc-defaults/apps/lab-client.yaml")),
        "apps/pharm-client.yaml" => Some(include_str!("../bioarc-defaults/apps/pharm-client.yaml")),
        "apps/repo-client.yaml" => Some(include_str!("../bioarc-defaults/apps/repo-client.yaml")),
        "apps/rx-client.yaml" => Some(include_str!("../bioarc-defaults/apps/rx-client.yaml")),
        "apps/version-dashboard.yaml" => Some(include_str!(
            "../bioarc-defaults/apps/version-dashboard.yaml"
        )),
        "packages/authentication.yaml" => Some(include_str!(
            "../bioarc-defaults/packages/authentication.yaml"
        )),
        "packages/core.yaml" => Some(include_str!("../bioarc-defaults/packages/core.yaml")),
        "packages/eslint-config.yaml" => Some(include_str!(
            "../bioarc-defaults/packages/eslint-config.yaml"
        )),
        "packages/form.yaml" => Some(include_str!("../bioarc-defaults/packages/form.yaml")),
        "packages/http-react.yaml" => {
            Some(include_str!("../bioarc-defaults/packages/http-react.yaml"))
        }
        "packages/i18n-react.yaml" => {
            Some(include_str!("../bioarc-defaults/packages/i18n-react.yaml"))
        }
        "packages/i18n.yaml" => Some(include_str!("../bioarc-defaults/packages/i18n.yaml")),
        "packages/icons.yaml" => Some(include_str!("../bioarc-defaults/packages/icons.yaml")),
        "packages/menu.yaml" => Some(include_str!("../bioarc-defaults/packages/menu.yaml")),
        "packages/network.yaml" => Some(include_str!("../bioarc-defaults/packages/network.yaml")),
        "packages/sidebar.yaml" => Some(include_str!("../bioarc-defaults/packages/sidebar.yaml")),
        "packages/table.yaml" => Some(include_str!("../bioarc-defaults/packages/table.yaml")),
        "packages/tailwind-config.yaml" => Some(include_str!(
            "../bioarc-defaults/packages/tailwind-config.yaml"
        )),
        "packages/typescript-config.yaml" => Some(include_str!(
            "../bioarc-defaults/packages/typescript-config.yaml"
        )),
        "packages/ui.yaml" => Some(include_str!("../bioarc-defaults/packages/ui.yaml")),
        "standards.yaml" => Some(include_str!("../bioarc-defaults/standards.yaml")),
        _ => None,
    }
}
