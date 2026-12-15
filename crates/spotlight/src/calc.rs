const MAX_CALC_DEPTH: usize = 64;

/// Lightweight recursive-descent arithmetic evaluator for Spotlight (`+ - * / ( )`).
pub fn eval_math_expression(input: &str) -> Option<f64> {
    let trimmed = input.trim();
    if trimmed.is_empty() || !trimmed.chars().any(|c| c.is_ascii_digit()) {
        return None;
    }
    // Must contain at least one operator or parentheses so plain numbers don't trigger calc
    if !trimmed
        .chars()
        .any(|c| matches!(c, '+' | '-' | '*' | '/' | '(' | ')'))
    {
        return None;
    }

    let bytes = trimmed.as_bytes();
    let mut pos = 0usize;
    let val = parse_expr(bytes, &mut pos, 0)?;
    skip_ws(bytes, &mut pos);
    if pos == bytes.len() && val.is_finite() {
        Some(val)
    } else {
        None
    }
}

fn skip_ws(b: &[u8], pos: &mut usize) {
    while *pos < b.len() && b[*pos].is_ascii_whitespace() {
        *pos += 1;
    }
}

fn parse_expr(b: &[u8], pos: &mut usize, depth: usize) -> Option<f64> {
    let mut left = parse_term(b, pos, depth)?;
    loop {
        skip_ws(b, pos);
        if *pos >= b.len() {
            break;
        }
        match b[*pos] {
            b'+' => {
                *pos += 1;
                left += parse_term(b, pos, depth)?;
            }
            b'-' => {
                *pos += 1;
                left -= parse_term(b, pos, depth)?;
            }
            _ => break,
        }
    }
    Some(left)
}

fn parse_term(b: &[u8], pos: &mut usize, depth: usize) -> Option<f64> {
    let mut left = parse_factor(b, pos, depth)?;
    loop {
        skip_ws(b, pos);
        if *pos >= b.len() {
            break;
        }
        match b[*pos] {
            b'*' => {
                *pos += 1;
                left *= parse_factor(b, pos, depth)?;
            }
            b'/' => {
                *pos += 1;
                let rhs = parse_factor(b, pos, depth)?;
                if rhs.abs() < f64::EPSILON {
                    return None;
                }
                left /= rhs;
            }
            _ => break,
        }
    }
    Some(left)
}

fn parse_factor(b: &[u8], pos: &mut usize, depth: usize) -> Option<f64> {
    if depth > MAX_CALC_DEPTH {
        return None;
    }
    skip_ws(b, pos);
    if *pos >= b.len() {
        return None;
    }
    if b[*pos] == b'-' {
        *pos += 1;
        return Some(-parse_factor(b, pos, depth + 1)?);
    }
    if b[*pos] == b'+' {
        *pos += 1;
        return parse_factor(b, pos, depth + 1);
    }
    if b[*pos] == b'(' {
        *pos += 1;
        let v = parse_expr(b, pos, depth + 1)?;
        skip_ws(b, pos);
        if *pos < b.len() && b[*pos] == b')' {
            *pos += 1;
            return Some(v);
        }
        return None;
    }

    let start = *pos;
    let mut has_dot = false;
    while *pos < b.len() {
        let ch = b[*pos];
        if ch.is_ascii_digit() {
            *pos += 1;
        } else if ch == b'.' && !has_dot {
            has_dot = true;
            *pos += 1;
        } else {
            break;
        }
    }
    if *pos == start {
        return None;
    }
    let s = std::str::from_utf8(&b[start..*pos]).ok()?;
    s.parse::<f64>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_expressions_with_precedence() {
        assert_eq!(eval_math_expression("2 + 3 * 4"), Some(14.0));
        assert_eq!(eval_math_expression("(2 + 3) * 4"), Some(20.0));
        assert_eq!(eval_math_expression("100 / 4 - 5.5"), Some(19.5));
        assert_eq!(eval_math_expression("1 / 0"), None);
        assert_eq!(eval_math_expression("chrome"), None);
    }

    #[test]
    fn rejects_deeply_nested_parentheses_and_unary_chains_without_stack_overflow() {
        assert_eq!(eval_math_expression("((((2 + 3) * 4) - 2) / 3)"), Some(6.0));

        let deep_parens = format!("{}1+1{}", "(".repeat(5000), ")".repeat(5000));
        assert_eq!(eval_math_expression(&deep_parens), None);

        let deep_unary = format!("{}1", "-".repeat(5000));
        assert_eq!(eval_math_expression(&deep_unary), None);
    }
}
