use super::*;
use crate::Terminal::Style::style;

fn document(input: &str) -> Text {
    let mut text = Text::default();
    render(&mut text, input);
    text
}

#[test]
fn inlineStylesComposeAndKeepChineseTextAndLiteralMarkers() {
    let doc =
        document(r#"**内存** - 总 156 GiB，可用 ***62 GiB***，~~旧~~，`**原文**`，\*字面\*。"#);
    assert_eq!(
        doc.unstyled(),
        "内存 - 总 156 GiB，可用 62 GiB，旧，**原文**，*字面*。"
    );
    for (value, expected) in [
        ("内存", Modifier::BOLD),
        ("62 GiB", Modifier::BOLD | Modifier::ITALIC),
        ("旧", Modifier::CROSSED_OUT),
        ("**原文**", Modifier::empty()),
    ] {
        let span = doc.rows[0].iter().find(|span| span.text == value).unwrap();
        assert_eq!(style(span.role).add_modifier, expected);
    }
}

#[test]
fn nestedBlocksReferencesAndCodeUseTheirOwnSyntax() {
    let doc = document(
        "# 标题\n\n> 3. [x] item\n>    - [ ] 子项\n\n~~~rs\n**literal**\n\n    end\n~~~\n\n[站点][r] ![星图](map.png) [^n]\n\n[r]: https://example.org\n\n[^n]: note\n\n---",
    );
    let body = doc.unstyled();
    for row in [
        "标题",
        "│ 3. ☑ item",
        "│    • ☐ 子项",
        "  **literal**",
        "      end",
        "站点 (https://example.org) 星图 (map.png) [n]",
        "[n] note",
        "────────",
    ] {
        assert!(body.contains(row), "{row} in {body}");
    }
}

#[test]
fn tablesAlignWideCellsAndRetainInlineFormattingAndSafety() {
    let doc = document(
        "| 项目 | 数量 |\n| :--- | ---: |\n| GPU | **2** |\n| 内存 | 62 |\n\n<div>raw</div>\n\nX\u{1b}[31m",
    );
    let body = doc.unstyled();
    assert!(body.contains("GPU  │    2"), "{body}");
    assert!(body.contains("内存 │   62"), "{body}");
    assert!(body.contains("<div>raw</div>") && body.contains("X�[31m"));
    assert!(!body.contains('\u{1b}'));
    assert!(
        doc.reflow(8)
            .iter()
            .all(|row| crate::Present::width(row) <= 8)
    );
}

#[test]
fn quoteAndListIndentContinueOnWrappedChineseLines() {
    let doc = document("> - 一二三四五六");
    let wrapped = doc.reflow(10);
    let plain: Vec<String> = wrapped
        .iter()
        .map(|r| r.iter().map(|s| s.text.as_str()).collect())
        .collect();
    assert_eq!(plain, ["│ • 一二三", "│   四五六"]);
}

#[test]
fn definitionsReferenceLinksAndIndentedCodeSurviveReflow() {
    let doc = document(
        "Heading\n=======\n\nTerm\n: definition\n\n### Code\n\n    x = '*literal*'\n\n<https://example.org>\n\n- first\n-",
    );
    let plain = doc.unstyled();
    for part in [
        "Heading",
        "Term\n· definition",
        "  x = '*literal*'",
        "https://example.org",
        "• first\n• ",
    ] {
        assert!(plain.contains(part), "{part} in {plain}");
    }
    assert_eq!(plain.matches("https://example.org").count(), 1);
}

#[test]
fn closingDelimiterFormatsTheAccumulatedStream() {
    assert_eq!(document("总数 **62").unstyled(), "总数 **62");
    let complete = document("总数 **62 GiB**");
    assert_eq!(complete.unstyled(), "总数 62 GiB");
    let quantity = complete.rows[0].last().unwrap();
    assert!(style(quantity.role).add_modifier.contains(Modifier::BOLD));
}

#[test]
fn longTableCellsWrapInsideTheirColumn() {
    let wide = "界".repeat(30);
    let doc = document(&format!(
        "| 内容 | B |\n| --- | --- |\n| {wide} | x |\n| end | y |"
    ));
    let columns: Vec<_> = doc
        .rows
        .iter()
        .map(|row| {
            let separator = row.iter().position(|span| span.text == " │ ").unwrap();
            crate::Present::width(&row[..separator])
        })
        .collect();
    assert_eq!(columns, [48, 48, 48, 48]);
    assert_eq!(doc.unstyled().matches('界').count(), 30);
}
