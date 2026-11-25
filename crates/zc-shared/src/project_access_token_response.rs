//! Port of `packages/shared/src/project-access-token-response.ts`: the success code of the
//! project access token envelope.

use zc_schema::{Schema, literal, union};

/// The success envelope code shared by the BigModel / Z.AI management API and the PAT issuing
/// API; it does not loosen the validation of the token content.
pub fn project_token_success_code_schema() -> Schema {
    union(vec![literal(200), literal(0), literal("200"), literal("0")])
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn accepts_the_four_success_codes() {
        let schema = project_token_success_code_schema();
        let cases = [json!(200), json!(0), json!("200"), json!("0")];
        for case in cases {
            assert_eq!(schema.parse(&case).expect("a success code"), case);
        }
    }

    #[test]
    fn rejects_every_other_value() {
        let schema = project_token_success_code_schema();
        let cases = [
            json!(1),
            json!("1"),
            json!(200.5),
            Value::Null,
            json!(""),
            json!(true),
            json!({}),
        ];
        for case in cases {
            assert!(schema.safe_parse(&case).error.is_some(), "{case}");
        }
    }

    // Printed by `./x js lanes/s07/probe_a.ts` (zod 4.6.5).
    #[test]
    fn the_issue_lists_each_literal_in_order() {
        let error = project_token_success_code_schema()
            .parse(&json!(1))
            .expect_err("1 is not a success code");
        assert_eq!(
            zc_json::stringify::to_string(&error.issues_json()),
            concat!(
                r#"[{"code":"invalid_union","errors":["#,
                r#"[{"code":"invalid_value","values":[200],"path":[],"message":"Invalid input: expected 200"}],"#,
                r#"[{"code":"invalid_value","values":[0],"path":[],"message":"Invalid input: expected 0"}],"#,
                r#"[{"code":"invalid_value","values":["200"],"path":[],"message":"Invalid input: expected \"200\""}],"#,
                r#"[{"code":"invalid_value","values":["0"],"path":[],"message":"Invalid input: expected \"0\""}]],"#,
                r#""path":[],"message":"Invalid input"}]"#
            )
        );
    }
}
