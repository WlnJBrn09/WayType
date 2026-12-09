//! Equations: a LaTeX-like source converted to a typeset linear form.

pub struct SymbolGroup {
    pub name: &'static str,
    pub icon: &'static str,
    pub items: &'static [(&'static str, &'static str)],
}

pub const GROUPS: &[SymbolGroup] = &[
    SymbolGroup {
        name: "Greek letters",
        icon: "\u{03B1}\u{03B2}\u{0394}",
        items: &[
            ("\u{03B1}", "\\alpha"), ("\u{03B2}", "\\beta"), ("\u{03B3}", "\\gamma"), ("\u{03B4}", "\\delta"), ("\u{03B5}", "\\epsilon"),
            ("\u{03B6}", "\\zeta"), ("\u{03B7}", "\\eta"), ("\u{03B8}", "\\theta"), ("\u{03B9}", "\\iota"), ("\u{03BA}", "\\kappa"),
            ("\u{03BB}", "\\lambda"), ("\u{03BC}", "\\mu"), ("\u{03BD}", "\\nu"), ("\u{03BE}", "\\xi"), ("\u{03C0}", "\\pi"),
            ("\u{03C1}", "\\rho"), ("\u{03C3}", "\\sigma"), ("\u{03C4}", "\\tau"), ("\u{03C5}", "\\upsilon"), ("\u{03C6}", "\\phi"),
            ("\u{03C7}", "\\chi"), ("\u{03C8}", "\\psi"), ("\u{03C9}", "\\omega"), ("\u{0393}", "\\Gamma"), ("\u{0394}", "\\Delta"),
            ("\u{0398}", "\\Theta"), ("\u{039B}", "\\Lambda"), ("\u{039E}", "\\Xi"), ("\u{03A0}", "\\Pi"), ("\u{03A3}", "\\Sigma"),
            ("\u{03A6}", "\\Phi"), ("\u{03A8}", "\\Psi"), ("\u{03A9}", "\\Omega"),
        ],
    },
    SymbolGroup {
        name: "Miscellaneous operations",
        icon: "\u{00B1}\u{221E}",
        items: &[
            ("\u{00B1}", "\\pm"), ("\u{2213}", "\\mp"), ("\u{00D7}", "\\times"), ("\u{00F7}", "\\div"), ("\u{22C5}", "\\cdot"),
            ("\u{221E}", "\\infty"), ("\u{2202}", "\\partial"), ("\u{2207}", "\\nabla"), ("\u{2200}", "\\forall"), ("\u{2203}", "\\exists"),
            ("\u{2205}", "\\emptyset"), ("\u{2229}", "\\cap"), ("\u{222A}", "\\cup"), ("\u{2218}", "\\circ"), ("\u{2026}", "\\ldots"),
            ("\u{00AC}", "\\neg"), ("\u{2227}", "\\wedge"), ("\u{2228}", "\\vee"), ("\u{2295}", "\\oplus"), ("\u{2297}", "\\otimes"),
        ],
    },
    SymbolGroup {
        name: "Relations",
        icon: "\u{2264}\u{2260}",
        items: &[
            ("\u{2264}", "\\le"), ("\u{2265}", "\\ge"), ("\u{2260}", "\\neq"), ("\u{2248}", "\\approx"), ("\u{2261}", "\\equiv"),
            ("\u{221D}", "\\propto"), ("\u{223C}", "\\sim"), ("\u{2282}", "\\subset"), ("\u{2283}", "\\supset"), ("\u{2286}", "\\subseteq"),
            ("\u{2287}", "\\supseteq"), ("\u{2208}", "\\in"), ("\u{2209}", "\\notin"), ("\u{226A}", "\\ll"), ("\u{226B}", "\\gg"),
            ("\u{22A5}", "\\perp"), ("\u{2225}", "\\parallel"),
        ],
    },
    SymbolGroup {
        name: "Math operators",
        icon: "\u{221A}\u{2211}",
        items: &[
            ("a/b", "\\frac{}{}"), ("x\u{207F}", "^{}"), ("x\u{2099}", "_{}"), ("\u{221A}", "\\sqrt{}"), ("\u{2211}", "\\sum"),
            ("\u{220F}", "\\prod"), ("\u{222B}", "\\int"), ("\u{222E}", "\\oint"), ("lim", "\\lim"), ("log", "\\log"),
            ("ln", "\\ln"), ("sin", "\\sin"), ("cos", "\\cos"), ("tan", "\\tan"),
        ],
    },
    SymbolGroup {
        name: "Arrows",
        icon: "\u{2192}\u{21D2}",
        items: &[
            ("\u{2190}", "\\leftarrow"), ("\u{2192}", "\\rightarrow"), ("\u{2191}", "\\uparrow"), ("\u{2193}", "\\downarrow"), ("\u{2194}", "\\leftrightarrow"),
            ("\u{21D0}", "\\Leftarrow"), ("\u{21D2}", "\\Rightarrow"), ("\u{21D4}", "\\Leftrightarrow"), ("\u{21A6}", "\\mapsto"), ("\u{27F6}", "\\longrightarrow"),
        ],
    },
];

fn symbol(name: &str) -> Option<&'static str> {
    for g in GROUPS {
        for (sym, cmd) in g.items {
            if cmd.trim_start_matches('\\') == name && !cmd.contains('{') {
                return Some(sym);
            }
        }
    }
    match name {
        "lt" => Some("<"),
        "gt" => Some(">"),
        "to" => Some("\u{2192}"),
        "deg" => Some("\u{00B0}"),
        "angle" => Some("\u{2220}"),
        "therefore" => Some("\u{2234}"),
        _ => None,
    }
}

fn sup(c: char) -> Option<char> {
    Some(match c {
        '0' => '\u{2070}', '1' => '\u{00B9}', '2' => '\u{00B2}', '3' => '\u{00B3}', '4' => '\u{2074}', '5' => '\u{2075}',
        '6' => '\u{2076}', '7' => '\u{2077}', '8' => '\u{2078}', '9' => '\u{2079}', '+' => '\u{207A}', '-' => '\u{207B}',
        '=' => '\u{207C}', '(' => '\u{207D}', ')' => '\u{207E}', 'n' => '\u{207F}', 'i' => '\u{2071}', 'x' => '\u{02E3}',
        'a' => '\u{1D43}', 'b' => '\u{1D47}', 'c' => '\u{1D9C}', 'd' => '\u{1D48}', 'e' => '\u{1D49}', 'k' => '\u{1D4F}',
        'm' => '\u{1D50}', 't' => '\u{1D57}', 'y' => '\u{02B8}',
        _ => return None,
    })
}

fn sub(c: char) -> Option<char> {
    Some(match c {
        '0' => '\u{2080}', '1' => '\u{2081}', '2' => '\u{2082}', '3' => '\u{2083}', '4' => '\u{2084}', '5' => '\u{2085}',
        '6' => '\u{2086}', '7' => '\u{2087}', '8' => '\u{2088}', '9' => '\u{2089}', '+' => '\u{208A}', '-' => '\u{208B}',
        '=' => '\u{208C}', '(' => '\u{208D}', ')' => '\u{208E}', 'a' => '\u{2090}', 'e' => '\u{2091}', 'o' => '\u{2092}',
        'x' => '\u{2093}', 'i' => '\u{1D62}', 'j' => '\u{2C7C}', 'n' => '\u{2099}', 'k' => '\u{2096}', 'm' => '\u{2098}',
        't' => '\u{209C}',
        _ => return None,
    })
}

fn read_group(chars: &[char], i: &mut usize) -> String {
    // reads {...} or a single char
    while *i < chars.len() && chars[*i] == ' ' {
        *i += 1;
    }
    if *i >= chars.len() {
        return String::new();
    }
    if chars[*i] == '{' {
        let mut depth = 0;
        let start = *i + 1;
        while *i < chars.len() {
            match chars[*i] {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        let s: String = chars[start..*i].iter().collect();
                        *i += 1;
                        return s;
                    }
                }
                _ => {}
            }
            *i += 1;
        }
        chars[start..].iter().collect()
    } else if chars[*i] == '\\' {
        let start = *i;
        *i += 1;
        while *i < chars.len() && chars[*i].is_ascii_alphabetic() {
            *i += 1;
        }
        chars[start..*i].iter().collect()
    } else {
        *i += 1;
        chars[*i - 1].to_string()
    }
}

fn script(s: &str, f: fn(char) -> Option<char>, fallback: &str, depth: usize) -> String {
    let inner = render(s, depth + 1);
    let mapped: Option<String> = inner.chars().map(f).collect();
    match mapped {
        Some(m) => m,
        None => format!("{fallback}({inner})"),
    }
}

/// Convert LaTeX-ish source into a readable Unicode rendering.
pub fn display_text(src: &str) -> String {
    render(src, 0)
}

/// Groups nested deeper than this are shown as written (no unbounded recursion).
const MAX_DEPTH: usize = 32;

fn render(src: &str, depth: usize) -> String {
    if depth > MAX_DEPTH {
        return src.to_string();
    }
    let chars: Vec<char> = src.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            '\\' => {
                let start = i + 1;
                i += 1;
                while i < chars.len() && chars[i].is_ascii_alphabetic() {
                    i += 1;
                }
                let name: String = chars[start..i].iter().collect();
                match name.as_str() {
                    "frac" => {
                        let a = read_group(&chars, &mut i);
                        let b = read_group(&chars, &mut i);
                        let a = render(&a, depth + 1);
                        let b = render(&b, depth + 1);
                        let wrap = |s: String| if s.chars().count() > 1 { format!("({s})") } else { s };
                        out.push_str(&format!("{}\u{2044}{}", wrap(a), wrap(b)));
                    }
                    "sqrt" => {
                        let a = render(&read_group(&chars, &mut i), depth + 1);
                        if a.chars().count() > 1 {
                            out.push_str(&format!("\u{221A}({a})"));
                        } else {
                            out.push_str(&format!("\u{221A}{a}"));
                        }
                    }
                    "lim" | "log" | "ln" | "sin" | "cos" | "tan" | "exp" | "max" | "min" => out.push_str(&name),
                    "" => {
                        if i < chars.len() {
                            out.push(chars[i]);
                            i += 1;
                        }
                    }
                    _ => match symbol(&name) {
                        Some(s) => out.push_str(s),
                        None => {
                            out.push('\\');
                            out.push_str(&name);
                        }
                    },
                }
                // swallow a single space after a command word
                if i < chars.len() && chars[i] == ' ' {
                    i += 1;
                }
            }
            '^' => {
                i += 1;
                let g = read_group(&chars, &mut i);
                out.push_str(&script(&g, sup, "^", depth));
            }
            '_' => {
                i += 1;
                let g = read_group(&chars, &mut i);
                out.push_str(&script(&g, sub, "_", depth));
            }
            '{' | '}' => i += 1,
            _ => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn eq() {
        assert_eq!(display_text("x^2 + y^{2}"), "x\u{00B2} + y\u{00B2}");
        assert_eq!(display_text("\\frac{a}{b}"), "a\u{2044}b");
        assert_eq!(display_text("\\alpha \\le \\pi"), "\u{03B1}\u{2264}\u{03C0}");
    }
    #[test]
    fn deep_nesting_terminates() {
        let src = "\\sqrt{".repeat(100_000);
        let _ = display_text(&src);
        let src = "x^{".repeat(100_000);
        let _ = display_text(&src);
    }
}
