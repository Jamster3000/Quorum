//! A simple echo route that returns the message sent in the request.
//!
//! Useful for testing that the server responds to a given request and that
//! the request is properly formatted.

use axum::Json;
use serde::{Deserialize, Serialize};

/// Request body of the echo endpoint.
#[derive(Deserialize)]
pub struct EchoRequest {
    pub message: String,
}

/// Response body of the echo endpoint.
#[derive(Serialize)]
pub struct EchoResponse {
    pub echoed: String,
}

/// Echoes back the message sent in the request.
///
/// # Arguments
/// * `payload` - The JSON payload containing the message to be echoed.
///
/// # Returns
/// A JSON response containing the echoed message.
///
/// # Example
/// ```
/// use axum::Json;
/// use quorum_core::routes::echo::{echo, EchoRequest};
///
/// # #[tokio::main]
/// # async fn main() {
/// let payload = Json(EchoRequest {
///     message: "Hello, world!".to_string(),
/// });
/// let response = echo(payload).await;
/// assert_eq!(response.echoed, "Hello, world!");
/// # }
/// ```
pub async fn echo(Json(payload): Json<EchoRequest>) -> Json<EchoResponse> {
    Json(EchoResponse {
        echoed: payload.message,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::Json;

    #[tokio::test]
    async fn echoes_the_message_back() {
        let response = echo(Json(EchoRequest {
            message: "hi".into(),
        }))
        .await;
        assert_eq!(response.echoed, "hi");
    }
}
