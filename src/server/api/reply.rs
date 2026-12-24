//! What a handler answers with. An error a use case returned carries its status with it
//! ([`HttpStatus`]), so a handler passes it on with `?`.

use std::fmt::Display;

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;

use crate::server::dto::ApiResponse;
use crate::server::error::HttpStatus;

pub type ApiReply<T> = Result<Json<ApiResponse<T>>, ApiFailure>;

/// A refusal or a failure, sent as the `ApiResponse` envelope with its `error` filled.
#[derive(Debug)]
pub struct ApiFailure {
    status: StatusCode,
    message: String,
}

impl ApiFailure {
    /// For a failure no error type describes.
    pub fn new(status: StatusCode, message: impl Into<String>) -> Self {
        Self { status, message: message.into() }
    }
}

impl<E: HttpStatus + Display> From<E> for ApiFailure {
    fn from(error: E) -> Self {
        Self::new(error.status_code(), error.to_string())
    }
}

impl IntoResponse for ApiFailure {
    fn into_response(self) -> Response {
        (self.status, ApiResponse::err::<()>(self.message)).into_response()
    }
}
