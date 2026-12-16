use std::sync::Arc;

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;

use crate::license::{LicenseStatus, LICENSE_UPDATER, PRO_LICENSE_DATA};
use crate::server::dto::{ApiResponse, SoftwareLicensesResponse, UpdateLicenseRequest};
use crate::session::state::AppState;

/// GET /api/about/license
pub async fn get_license() -> impl IntoResponse {
    let active = crate::license::is_pro_active();
    let details = if active {
        if let Some(lock) = PRO_LICENSE_DATA.get() {
            if let Ok(data) = lock.read() {
                data.clone()
            } else {
                None
            }
        } else {
            None
        }
    } else {
        None
    };

    (
        StatusCode::OK,
        ApiResponse::ok(LicenseStatus { active, details }),
    )
}

/// POST /api/about/license
pub async fn update_license(
    State(state): State<Arc<AppState>>,
    axum::extract::Json(payload): axum::extract::Json<UpdateLicenseRequest>,
) -> impl IntoResponse {
    if let Some(updater) = LICENSE_UPDATER.get() {
        match updater(payload.token) {
            Ok(details) => {
                // A licence activated after startup: the benchmark did not run then. Under a
                // running capture it waits for the capture's end (`end_capture_state`).
                if !super::ai_compute::capture_running(state.capture_state()) {
                    crate::render::denoise::ai::start_benchmark(&state.plugins);
                }
                (
                    StatusCode::OK,
                    ApiResponse::ok(LicenseStatus {
                        active: true,
                        details: Some(details),
                    }),
                )
            }
            Err(e) => (StatusCode::BAD_REQUEST, ApiResponse::<()>::err(&e)),
        }
    } else {
        (
            StatusCode::NOT_IMPLEMENTED,
            ApiResponse::<()>::err("License updater not registered (Community Version)"),
        )
    }
}

/// GET /api/about/software-licenses
pub async fn get_software_licenses() -> impl IntoResponse {
    let texts = crate::license_texts::license_texts();
    let version = crate::app::APP_VERSION
        .get()
        .cloned()
        .unwrap_or_else(|| "Unknown".to_string());

    (
        StatusCode::OK,
        ApiResponse::ok(SoftwareLicensesResponse {
            version,
            core_license: texts.core.to_owned(),
            third_party_licenses: texts.third_party.to_owned(),
        }),
    )
}

#[cfg(test)]
mod tests {
    use axum::response::IntoResponse;

    use super::get_software_licenses;
    use crate::license_texts::{install, LicenseTexts};

    /// The texts come from the binary, so the answer is the same whatever directory it
    /// runs in (an AppImage's is the user's), and it always carries the notice. The only
    /// test in this process that installs texts, as `app::run` does.
    #[tokio::test]
    async fn serves_the_compiled_in_texts() {
        install(LicenseTexts::COMMUNITY);
        let response = get_software_licenses().await.into_response();
        let body = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();

        assert_eq!(json["data"]["core_license"], LicenseTexts::COMMUNITY.core);
        assert_eq!(json["data"]["third_party_licenses"], LicenseTexts::COMMUNITY.third_party);
    }
}
