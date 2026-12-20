use std::sync::Arc;

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;

use crate::license::{LicenseStatus, LICENSE_UPDATER, PRO_LICENSE_DATA};
use crate::server::dto::{ApiResponse, CoreLicense, CreditsResponse, SoftwareLicensesResponse, UpdateLicenseRequest};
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

/// The build's version and the installed core licence.
fn core_license() -> CoreLicense {
    let texts = crate::license_texts::license_texts();
    let version = crate::app::APP_VERSION
        .get()
        .cloned()
        .unwrap_or_else(|| "Unknown".to_string());
    CoreLicense { version, core_title: texts.core_title.to_owned(), core_license: texts.core.to_owned() }
}

/// GET /api/about/software-licenses: the EULA gate shows the notice whole.
pub async fn get_software_licenses() -> impl IntoResponse {
    let third_party_licenses = crate::license_texts::license_texts().third_party.to_owned();
    (StatusCode::OK, ApiResponse::ok(SoftwareLicensesResponse { core: core_license(), third_party_licenses }))
}

/// GET /api/about/credits: About reads the notice by component (~1 ms of parsing, not cached).
pub async fn get_credits() -> impl IntoResponse {
    let texts = crate::license_texts::license_texts();
    let third_party = crate::notice::third_party(texts.third_party, &crate::credits::credits_for(texts.credits));
    (StatusCode::OK, ApiResponse::ok(CreditsResponse { core: core_license(), third_party }))
}

#[cfg(test)]
mod tests {
    use axum::response::IntoResponse;

    use super::{get_credits, get_software_licenses};
    use crate::license_texts::{install, LicenseTexts};

    async fn json(response: impl IntoResponse) -> serde_json::Value {
        let body = axum::body::to_bytes(response.into_response().into_body(), usize::MAX).await.unwrap();
        serde_json::from_slice::<serde_json::Value>(&body).unwrap()["data"].take()
    }

    fn keys(object: &serde_json::Value) -> Vec<String> {
        let mut keys: Vec<_> = object.as_object().unwrap().keys().cloned().collect();
        keys.sort();
        keys
    }

    /// The texts come from the binary, so the answers are the same whatever directory it runs
    /// in (an AppImage's is the user's). The only test in this process that installs texts, as
    /// `app::run` does. Each answer carries one form of the notice: both doubled About's.
    #[tokio::test]
    async fn serves_the_compiled_in_texts_one_form_of_the_notice_each() {
        install(LicenseTexts::COMMUNITY);
        let eula = json(get_software_licenses().await).await;
        assert_eq!(keys(&eula), ["core_license", "core_title", "third_party_licenses", "version"]);
        assert_eq!(eula["core_title"], LicenseTexts::COMMUNITY.core_title);
        assert_eq!(eula["core_license"], LicenseTexts::COMMUNITY.core);
        assert_eq!(eula["third_party_licenses"], LicenseTexts::COMMUNITY.third_party);

        let about = json(get_credits().await).await;
        assert_eq!(keys(&about), ["core_license", "core_title", "credits", "notes", "others", "texts", "version"]);
        assert_eq!(about["core_title"], eula["core_title"]);
        assert_eq!(about["core_license"], eula["core_license"]);
        let notice = crate::notice::third_party(LicenseTexts::COMMUNITY.third_party, &crate::credits::credits_for(&[]));
        assert_eq!(about["credits"], serde_json::to_value(&notice.credits).unwrap());
        assert_eq!(about["others"], serde_json::to_value(&notice.others).unwrap());
        assert_eq!(about["notes"], serde_json::to_value(&notice.notes).unwrap());
        assert_eq!(about["texts"], serde_json::to_value(&notice.texts).unwrap());
        // The wire shape the Credits tab reads: what an entry is for, never how it is checked.
        let first = &about["credits"][0];
        assert_eq!(first["title"], "Image formats");
        assert_eq!(keys(&first["credits"][0]), ["acknowledgement", "by", "licences", "name", "texts", "url", "used_for"]);
    }
}
