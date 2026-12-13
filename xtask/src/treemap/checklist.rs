//! Completion counts per numbered section of `TASK.md`.
//!
//! A section starts at a level-2 heading of the form `## <number>. <name>`
//! and runs until the next heading of level 1 or 2; deeper headings stay
//! inside it. Every checkbox item (`- [ ]`, `- [x]`, `- [X]`, also with `*`
//! or `+` bullets) counts as one item at any nesting depth, so a parent and
//! each of its sub-items are counted separately. Items outside a numbered
//! section and anything inside fenced code blocks are ignored, and sections
//! without any item are dropped.

/// One numbered `## N. Name` section of `TASK.md`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    /// Section number as written, e.g. `"4"`.
    pub number: String,
    /// Section title without its number, e.g. `"Capture and GPU pipeline"`.
    pub name: String,
    /// Checked items, nested ones included.
    pub done: u32,
    /// All checkbox items, nested ones included.
    pub total: u32,
}

impl Section {
    /// `"<number>. <name>"`, as written in the heading.
    pub fn title(&self) -> String {
        format!("{}. {}", self.number, self.name)
    }

    /// Completion in thousandths, rounded down: 1000 only when every item
    /// is done, 0 for a section without items.
    pub fn permille(&self) -> u32 {
        permille(self.done, self.total)
    }
}

/// `done / total` in thousandths, rounded down; 0 when `total` is 0.
pub fn permille(done: u32, total: u32) -> u32 {
    if total == 0 {
        return 0;
    }
    let ratio = u64::from(done.min(total)) * 1000 / u64::from(total);
    u32::try_from(ratio).unwrap_or(1000)
}

/// Read the numbered sections of a `TASK.md` document, in document order.
pub fn parse(markdown: &str) -> Vec<Section> {
    let mut sections = Vec::new();
    let mut current: Option<Section> = None;
    let mut fence: Option<char> = None;

    for line in markdown.lines() {
        let trimmed = line.trim_start();
        if let Some(marker) = fence_marker(trimmed) {
            match fence {
                None => fence = Some(marker),
                Some(open) if open == marker => fence = None,
                Some(_) => {}
            }
            continue;
        }
        if fence.is_some() {
            continue;
        }
        if let Some((level, text)) = heading(line) {
            if level <= 2 {
                sections.extend(current.take());
                current = if level == 2 { numbered(text) } else { None };
            }
            continue;
        }
        if let (Some(section), Some(checked)) = (current.as_mut(), checkbox(trimmed)) {
            section.total += 1;
            if checked {
                section.done += 1;
            }
        }
    }
    sections.extend(current);
    sections.retain(|section| section.total > 0);
    sections
}

/// The fence character if `trimmed` opens or closes a fenced code block.
fn fence_marker(trimmed: &str) -> Option<char> {
    ["```", "~~~"]
        .into_iter()
        .find(|fence| trimmed.starts_with(fence))
        .and_then(|fence| fence.chars().next())
}

/// Level and text of an ATX heading such as `## 4. Capture`.
fn heading(line: &str) -> Option<(usize, &str)> {
    let level = line.chars().take_while(|&c| c == '#').count();
    if !(1..=6).contains(&level) {
        return None;
    }
    let rest = &line[level..];
    if rest.is_empty() {
        return Some((level, ""));
    }
    rest.strip_prefix([' ', '\t'])
        .map(|text| (level, text.trim()))
}

/// A section for heading text of the form `<digits>. <name>`.
fn numbered(text: &str) -> Option<Section> {
    let (number, name) = text.split_once(". ")?;
    if number.is_empty() || !number.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    Some(Section {
        number: number.to_owned(),
        name: name.to_owned(),
        done: 0,
        total: 0,
    })
}

/// `Some(checked)` if `trimmed` is a checkbox list item.
fn checkbox(trimmed: &str) -> Option<bool> {
    let rest = trimmed.strip_prefix(['-', '*', '+'])?.strip_prefix(' ')?;
    let rest = rest.strip_prefix('[')?;
    let mut chars = rest.chars();
    let checked = match chars.next()? {
        ' ' => false,
        'x' | 'X' => true,
        _ => return None,
    };
    let after = chars.as_str().strip_prefix(']')?;
    (after.is_empty() || after.starts_with([' ', '\t'])).then_some(checked)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = "\
# Checklist

- [x] Ignored: before the first section.

## 0. Rules
- [x] One-time action.
- [ ] Standing rule.
  - [x] 0.2a Nested and done.

## 1. Capture
Some prose with [x] in it, and a non-item - [x]inline.
- [ ] Display capture.
  - [x] 1.1a Windows.
  - [X] 1.1b Linux, upper-case X.
    - [ ] 1.1b.1 Deeper still.
* [x] Star bullet.
+ [ ] Plus bullet.
- [?] Not a checkbox.
- [] Not a checkbox either.

### A sub-heading keeps the section
- [x] Still in section 1.

## 2. Empty section
No items here.

## Evidence template

- [x] Ignored: unnumbered heading.

```text
- [x] Ignored: fenced code.
```

## 3. Last
~~~
```
- [ ] Ignored: a backtick line does not close a tilde fence.
~~~
- [ ] Open item.
";

    fn section(number: &str, name: &str, done: u32, total: u32) -> Section {
        Section {
            number: number.into(),
            name: name.into(),
            done,
            total,
        }
    }

    #[test]
    fn counts_done_and_total_per_section_with_nested_items() {
        assert_eq!(
            parse(FIXTURE),
            vec![
                section("0", "Rules", 2, 3),
                section("1", "Capture", 4, 7),
                section("3", "Last", 0, 1),
            ]
        );
    }

    #[test]
    fn items_outside_numbered_sections_are_ignored() {
        let markdown = "- [x] before\n## Notes\n- [x] unnumbered\n# 7. Level one\n- [x] h1\n";
        assert_eq!(parse(markdown), Vec::<Section>::new());
    }

    #[test]
    fn a_level_one_heading_closes_the_section() {
        let markdown = "## 4. Pipeline\n- [x] in\n# Appendix\n- [ ] out\n";
        assert_eq!(parse(markdown), vec![section("4", "Pipeline", 1, 1)]);
    }

    #[test]
    fn line_endings_do_not_change_the_counts() {
        assert_eq!(parse(&FIXTURE.replace('\n', "\r\n")), parse(FIXTURE));
    }

    #[test]
    fn titles_keep_the_number() {
        assert_eq!(section("12", "Plugins", 0, 6).title(), "12. Plugins");
    }

    #[test]
    fn permille_rounds_down_and_reaches_1000_only_when_complete() {
        assert_eq!(permille(2, 3), 666);
        assert_eq!(permille(999, 1000), 999);
        assert_eq!(permille(305, 306), 996);
        assert_eq!(permille(306, 306), 1000);
        assert_eq!(permille(0, 0), 0);
        assert_eq!(permille(7, 5), 1000);
    }
}
