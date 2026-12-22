//! Port of `apps/zcode-cli/packages/adapters/src/image/image-budget.ts` (53 lines): the byte and
//! token budget an image must fit for the model, and the request validation.
//!
//! Difference: the contract's `ImagePrepareForModelRequest` holds `maxDimension`,
//! `maxBase64Bytes`, `maxRawBytes` and `maxTokens` as integers (`i64`), so `Math.floor` is the
//! identity and `Number.isFinite` always holds; only the `<= 0` checks can fail. A fractional
//! budget of the original cannot be expressed (see lanes/t20/STATUS.md, Requests).

use zc_contracts::interfaces::image_processor_port::{
    ImagePrepareForModelRequest, ImageProcessorErrorCode, ImageProcessorErrorDetails,
    ImageProcessorPortError, create_image_processor_error,
};

/// `ImageBudget`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImageBudget {
    pub max_base64_bytes: i64,
    pub max_raw_bytes: i64,
    pub max_tokens: Option<i64>,
    pub token_to_base64_char_ratio: f64,
}

const DEFAULT_TOKEN_TO_BASE64_CHAR_RATIO: f64 = 0.125;

/// `createImageBudget`.
pub fn create_image_budget(request: &ImagePrepareForModelRequest) -> ImageBudget {
    ImageBudget {
        max_base64_bytes: request.max_base64_bytes,
        max_raw_bytes: request.max_raw_bytes,
        max_tokens: request.max_tokens,
        token_to_base64_char_ratio: request
            .token_to_base64_char_ratio
            .unwrap_or(DEFAULT_TOKEN_TO_BASE64_CHAR_RATIO),
    }
}

/// `validatePrepareRequest`: the three limits must be positive.
pub fn validate_prepare_request(
    request: &ImagePrepareForModelRequest,
) -> Result<(), ImageProcessorPortError> {
    let invalid = |message: &str| {
        Err(create_image_processor_error(ImageProcessorErrorDetails {
            code: ImageProcessorErrorCode::InvalidRequest,
            message: message.to_string(),
            cause: None,
        }))
    };
    if request.max_dimension <= 0 {
        return invalid("Image resize maxDimension must be a positive finite number");
    }
    if request.max_base64_bytes <= 0 {
        return invalid("Image maxBase64Bytes must be a positive finite number");
    }
    if request.max_raw_bytes <= 0 {
        return invalid("Image maxRawBytes must be a positive finite number");
    }
    Ok(())
}

/// `fitsImageBudget`: raw bytes, base64 length and, when a token limit is set, the estimated
/// tokens (`ceil(base64 * ratio)`).
pub fn fits_image_budget(buffer: &[u8], budget: &ImageBudget) -> bool {
    let byte_length = i64::try_from(buffer.len()).unwrap_or(i64::MAX);
    let base64_bytes = base64_encoded_length(byte_length);
    if byte_length > budget.max_raw_bytes {
        return false;
    }
    if base64_bytes > budget.max_base64_bytes {
        return false;
    }
    match budget.max_tokens {
        None => true,
        Some(max_tokens) => {
            (base64_bytes as f64 * budget.token_to_base64_char_ratio).ceil() <= max_tokens as f64
        }
    }
}

/// `base64EncodedLength`.
fn base64_encoded_length(byte_length: i64) -> i64 {
    (byte_length + 2) / 3 * 4
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROBE: &str = include_str!("../../../../lanes/t20/image_small_probe.out");

    fn request(
        max_dimension: i64,
        max_base64_bytes: i64,
        max_raw_bytes: i64,
        max_tokens: Option<i64>,
        ratio: Option<f64>,
    ) -> ImagePrepareForModelRequest {
        ImagePrepareForModelRequest {
            data: Vec::new(),
            media_type: "image/png".into(),
            max_dimension,
            trace: None,
            max_base64_bytes,
            max_raw_bytes,
            max_tokens,
            token_to_base64_char_ratio: ratio,
        }
    }

    #[test]
    fn budgets_equal_the_original() {
        let rows: Vec<&str> = PROBE.lines().filter(|l| l.starts_with("fits\t")).collect();
        assert!(!rows.is_empty());
        for row in rows {
            let f: Vec<&str> = row.split('\t').collect();
            let len: usize = f[1].parse().unwrap();
            let max_tokens = (f[4] != "-").then(|| f[4].parse().unwrap());
            let ratio = (f[5] != "-").then(|| f[5].parse().unwrap());
            let budget = create_image_budget(&request(
                1,
                f[2].parse().unwrap(),
                f[3].parse().unwrap(),
                max_tokens,
                ratio,
            ));
            assert_eq!(
                fits_image_budget(&vec![0; len], &budget).to_string(),
                f[6],
                "{row}"
            );
        }
        let rows: Vec<&str> = PROBE
            .lines()
            .filter(|l| l.starts_with("validate\t"))
            .collect();
        assert!(!rows.is_empty());
        for row in rows {
            let f: Vec<&str> = row.split('\t').collect();
            let n = |i: usize| f[i].parse::<i64>().unwrap();
            let out = match validate_prepare_request(&request(n(1), n(2), n(3), None, None)) {
                Ok(()) => "ok".to_string(),
                Err(error) => format!(
                    "{} {}",
                    serde_json::to_value(error.code).unwrap().as_str().unwrap(),
                    error.message
                ),
            };
            assert_eq!(out, f[4], "{row}");
        }
    }
}
