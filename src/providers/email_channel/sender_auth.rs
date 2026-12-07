//! Whether the receiving mail server vouched for a message's From domain.
//!
//! Only the topmost `Authentication-Results` header is read, and only when its
//! authserv-id is the configured one: the receiving server prepends its own
//! header, so anything below it came with the message.

const HEADER: &str = "Authentication-Results";

/// True when the trusted server's verdict shows DMARC passing for the From
/// domain, or DKIM or SPF passing for a domain aligned with it.
pub(super) fn from_domain_verified(
    parsed: &mail_parser::Message<'_>,
    from: &str,
    trusted_authserv_id: &str,
) -> bool {
    let Some(from_domain) = domain_of(from) else {
        return false;
    };
    let Some((_, value)) = parsed
        .headers_raw()
        .find(|(name, _)| name.eq_ignore_ascii_case(HEADER))
    else {
        return false;
    };
    let mut statements = statements(value).into_iter();
    let Some(authserv) = statements.next() else {
        return false;
    };
    if !authserv
        .first()
        .is_some_and(|id| id.eq_ignore_ascii_case(trusted_authserv_id.trim()))
    {
        return false;
    }
    statements.any(|tokens| vouches_for(&tokens, &from_domain))
}

fn vouches_for(tokens: &[String], from_domain: &str) -> bool {
    let Some((method, result)) = tokens.first().and_then(|t| t.split_once('=')) else {
        return false;
    };
    if !result.eq_ignore_ascii_case("pass") {
        return false;
    }
    let property = |name: &str| {
        tokens[1..].iter().find_map(|token| {
            let (key, value) = token.split_once('=')?;
            key.eq_ignore_ascii_case(name).then_some(value)
        })
    };
    let method = method.split('/').next().unwrap_or_default();
    if method.eq_ignore_ascii_case("dmarc") {
        property("header.from").and_then(domain_of).as_deref() == Some(from_domain)
    } else if method.eq_ignore_ascii_case("dkim") {
        ["header.d", "header.i"]
            .into_iter()
            .filter_map(property)
            .filter_map(domain_of)
            .any(|domain| aligned(&domain, from_domain))
    } else if method.eq_ignore_ascii_case("spf") {
        property("smtp.mailfrom")
            .and_then(domain_of)
            .is_some_and(|domain| aligned(&domain, from_domain))
    } else {
        false
    }
}

/// Relaxed alignment: the same domain, or one a subdomain of the other.
fn aligned(domain: &str, from_domain: &str) -> bool {
    domain == from_domain
        || (domain.contains('.') && from_domain.ends_with(&format!(".{domain}")))
        || domain.ends_with(&format!(".{from_domain}"))
}

/// The lowercase domain of an address, or of a bare domain.
fn domain_of(value: &str) -> Option<String> {
    let domain = value
        .rsplit_once('@')
        .map_or(value, |(_, domain)| domain)
        .trim()
        .trim_end_matches('.')
        .to_ascii_lowercase();
    (!domain.is_empty() && !domain.contains(char::is_whitespace)).then_some(domain)
}

/// Split a header value into `;`-separated statements of whitespace-separated
/// tokens, dropping comments, unquoting values and joining `key = value`.
fn statements(value: &str) -> Vec<Vec<String>> {
    let mut statements = Vec::new();
    let mut tokens: Vec<Token> = Vec::new();
    let mut token = Token::default();
    let mut depth = 0usize;
    let mut quoted = false;
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if quoted {
            match c {
                '"' => quoted = false,
                '\\' => token.push_quoted(chars.next()),
                _ => token.push_quoted(Some(c)),
            }
            continue;
        }
        if depth > 0 {
            match c {
                '(' => depth += 1,
                ')' => depth -= 1,
                '\\' => {
                    chars.next();
                }
                _ => {}
            }
            continue;
        }
        match c {
            '"' => quoted = true,
            '(' => {
                depth = 1;
                push_token(&mut tokens, &mut token);
            }
            ';' => {
                push_token(&mut tokens, &mut token);
                statements.push(std::mem::take(&mut tokens));
            }
            c if c.is_whitespace() => push_token(&mut tokens, &mut token),
            _ => token.push_bare(c),
        }
    }
    push_token(&mut tokens, &mut token);
    statements.push(tokens);
    statements
        .into_iter()
        .map(join_assignments)
        .filter(|tokens| !tokens.is_empty())
        .collect()
}

#[derive(Default)]
struct Token {
    text: String,
    awaits_value: bool,
    starts_bare_equals: bool,
}

impl Token {
    fn push_bare(&mut self, c: char) {
        self.starts_bare_equals |= self.text.is_empty() && c == '=';
        self.awaits_value = c == '=';
        self.text.push(c);
    }

    fn push_quoted(&mut self, c: Option<char>) {
        self.awaits_value = false;
        self.text.extend(c);
    }
}

fn push_token(tokens: &mut Vec<Token>, token: &mut Token) {
    if !token.text.is_empty() {
        tokens.push(std::mem::take(token));
    }
}

fn join_assignments(tokens: Vec<Token>) -> Vec<String> {
    let mut joined: Vec<Token> = Vec::new();
    for token in tokens {
        match joined.last_mut() {
            Some(last) if last.awaits_value || token.starts_bare_equals => {
                last.text.push_str(&token.text);
                last.awaits_value = token.awaits_value;
            }
            _ => joined.push(token),
        }
    }
    joined.into_iter().map(|t| t.text).collect()
}

#[cfg(test)]
#[path = "sender_auth_tests.rs"]
mod tests;
