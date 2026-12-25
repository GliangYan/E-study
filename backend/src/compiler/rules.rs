use super::*;
pub fn list(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
pub fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
fn normalize(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}
fn accepted(parts: &[&str], blanks: &[Value], rest: &str) -> bool {
    let Some(rest) = rest.strip_prefix(parts[0]) else {
        return false;
    };
    let Some((first, others)) = blanks.split_first() else {
        return rest.is_empty();
    };
    list(first).iter().any(|b| {
        rest.strip_prefix(text(b))
            .is_some_and(|tail| accepted(&parts[1..], others, tail))
    })
}
fn passed() -> Value {
    json!({"status":"passed","feedback":"语境与表达均符合要求","checks":(["Vocabulary","Grammar","Context"].map(|name|json!({"name":name,"passed":true}))),"diagnostics":[]})
}
fn failure(problem: &Value, original: &str) -> Value {
    json!({"status":"failed","feedback":"请修改后重新编译","checks":[],"diagnostics":[{"code":problem["code"],"original":original,"message":problem["message"]}]})
}
pub fn local(task: &Value, answer: &str) -> Option<Value> {
    let mode = text(&task["mode"]);
    if mode == "unit" && normalize(answer) == normalize(text(&task["solution"])) {
        let mut checks = vec![
            json!({"name":"Target vocabulary","passed":true,"point":"词汇运用","reason":task["word"]}),
        ];
        checks.extend(list(&task["requirements"]).iter().map(
            |name| json!({"name":name,"passed":true,"point":name,"reason":"匹配已验证的参考表达"}),
        ));
        return Some(
            json!({"status":"passed","checks":checks,"feedback":"匹配参考表达","diagnostics":[]}),
        );
    }
    if !matches!(mode, "compile" | "debug") {
        return None;
    }
    let a = normalize(answer);
    if a == normalize(text(&task["solution"])) {
        return Some(passed());
    }
    let sentence = normalize(text(&task["sentence"]));
    if mode == "debug" {
        if a == sentence {
            let faults = list(&task["faults"])
                .iter()
                .map(|f| json!({"code":f["code"],"original":f["original"],"message":f["message"]}))
                .collect::<Vec<_>>();
            return Some(
                json!({"status":"failed","diagnostics":faults,"feedback":"句子中仍有需要修改的地方","checks":[]}),
            );
        }
        return None;
    }
    let parts = sentence.split("___").collect::<Vec<_>>();
    let blanks = list(&task["blanks"]);
    if parts.len() != blanks.len() + 1 {
        return None;
    }
    if accepted(&parts, blanks, &a) {
        return Some(passed());
    }
    if a.contains("___") {
        return Some(failure(
            &json!({"code":"INCOMPLETE","message":"还有未填写的空格"}),
            "___",
        ));
    }
    for error in list(&task["errors"]) {
        let mut variants = blanks.to_vec();
        let i = error["index"].as_u64()? as usize;
        *variants.get_mut(i)? = json!([error["input"]]);
        if accepted(&parts, &variants, &a) {
            return Some(failure(error, text(&error["input"])));
        }
    }
    None
}
// Never return a model-suggested solution inside a failed diagnostic or its check details.
pub fn protect(task: &Value, answer: &str, result: &mut Value) {
    if result["status"] == "passed" || task["mode"] == "refactor" {
        return;
    }
    let mut hidden = vec![text(&task["solution"])];
    hidden.extend(list(&task["blanks"]).iter().flat_map(list).map(text));
    hidden.extend(
        list(&task["faults"])
            .iter()
            .map(|f| text(&f["replacement"])),
    );
    let mask = |field: &mut Value| {
        let Some(value) = field.as_str() else { return };
        let mut message = value.to_string();
        for term in hidden.iter().filter(|v| {
            !v.is_empty() && !answer.split_whitespace().any(|w| w.eq_ignore_ascii_case(v))
        }) {
            let lower = message.to_ascii_lowercase();
            for (i, _) in lower.rmatch_indices(&term.to_ascii_lowercase()) {
                if !lower[..i].ends_with(|c: char| c.is_ascii_alphabetic())
                    && !lower[i + term.len()..].starts_with(|c: char| c.is_ascii_alphabetic())
                {
                    message.replace_range(i..i + term.len(), "___");
                }
            }
        }
        *field = json!(message);
    };
    mask(&mut result["feedback"]);
    for key in ["diagnostics", "checks"] {
        if let Some(entries) = result[key].as_array_mut() {
            for entry in entries {
                for k in ["reason", "hint", "message", "point"] {
                    if let Some(field) = entry.get_mut(k) {
                        mask(field)
                    }
                }
            }
        }
    }
}

// Offsets are derived from unmodified editor text. Ambiguous fragments get no marker.
pub fn locate(answer: &str, result: &mut Value) {
    if let Some(ds) = result["diagnostics"].as_array_mut() {
        for d in ds {
            let original = text(&d["original"]);
            if original.is_empty() {
                continue;
            }
            if let Some((i, _)) = answer
                .match_indices(original)
                .next()
                .filter(|(i, _)| answer.rfind(original) == Some(*i))
            {
                let start = answer[..i].encode_utf16().count();
                let end = start + original.encode_utf16().count();
                d["start"] = json!(start);
                d["end"] = json!(end);
            }
        }
    }
}
pub async fn grade(
    s: &AppState,
    uid: i64,
    c: &CompilerSettings,
    task: &Value,
    answer: &str,
    style: &str,
    forms: &Value,
) -> AppResult<Value> {
    let op = match c.mode.as_str() {
        "refactor" => "rewrite",
        "debug" => "diagnose",
        _ => "grade",
    };
    let mut req = c.request(op, json!([task["word"]]));
    let unit = c.mode == "unit";
    let tests = if unit {
        task["requirements"].clone()
    } else {
        json!(["Vocabulary", "Grammar", "Context"])
    };
    req["task"] = json!({"instruction":task["instruction"],"sentence":task["sentence"],"translation":task["translation"]});
    req["answer"] = json!(answer);
    req["tests"] = tests;
    req["style"] = json!(style);
    let found = if unit {
        let lower = answer.to_ascii_lowercase();
        let has = |word: &str| {
            !word.is_empty()
                && lower
                    .match_indices(&word.to_ascii_lowercase())
                    .any(|(i, _)| {
                        !lower[..i].ends_with(char::is_alphabetic)
                            && !lower[i + word.len()..].starts_with(char::is_alphabetic)
                    })
        };
        let found = has(text(&task["word"]))
            || list(forms).iter().any(|f| {
                matches!(text(&f["kind"]), "p" | "d" | "i" | "3" | "s" | "r" | "t")
                    && has(text(&f["word"]))
            });
        if !found {
            // Dictionary forms are incomplete. Let the grader check unseen inflections.
            req["tests"]
                .as_array_mut()
                .expect("validated requirements")
                .push(json!(format!(
                    "是否使用了 {} 或它的正确词形",
                    text(&task["word"])
                )));
        }
        found
    } else {
        false
    };
    let mut result = match infer(s, uid, &req).await {
        Ok(r) => r,
        Err(AppError::RateLimited) => return Err(AppError::RateLimited),
        Err(e) => {
            json!({"status":"needs_review","diagnostics":[],"checks":[],"feedback":format!("{}。暂不判错，可稍后重新提交",e)})
        }
    };
    if found && let Some(checks) = result["checks"].as_array_mut() {
        checks.insert(0,json!({"name":"Target vocabulary","passed":found,"point":"词汇运用","reason":"匹配到目标词或词典词形","hint":task["word"]}));
    }
    Ok(result)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compile() {
        let q = json!({"mode":"compile","sentence":"We ___ it ___.","solution":"We did it well.","blanks":[["did"],["well","right"]],"errors":[{"index":0,"input":"does","code":"SUBJECT_VERB_AGREEMENT","message":"主谓一致"}]});
        assert_eq!(local(&q, " We did  it right.").unwrap()["status"], "passed");
        assert_eq!(local(&q, "We does it well.").unwrap()["status"], "failed");
        assert!(local(&q, "We have done it well.").is_none());
        assert!(local(&q, "we did it well").is_none());
    }
    #[test]
    fn failed_feedback_cannot_reveal_solution() {
        let mut result = json!({"status":"failed","feedback":"答案是Effect","checks":[{"hint":"try effect instead"}]});
        protect(
            &json!({"solution":"An effect.","blanks":[["effect"]]}),
            "An affect.",
            &mut result,
        );
        assert!(!result.to_string().to_lowercase().contains("effect"));
    }
    #[test]
    fn offsets() {
        let mut r = json!({"diagnostics":[{"original":"go"},{"original":"a"},{"original":"no"}]});
        locate("😀 a go a", &mut r);
        assert_eq!(r["diagnostics"][0]["start"], 5);
        assert!(r["diagnostics"][1]["start"].is_null());
        assert!(r["diagnostics"][2]["start"].is_null());
    }
}
