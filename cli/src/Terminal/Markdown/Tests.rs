use super::*;
use crate::Terminal::Style::Style;

fn Document(Input: &str) -> Text {
    let mut Text = Text::default();
    Render(&mut Text, Input);
    Text
}

#[test]
fn InlineStylesComposeAndKeepChineseTextAndLiteralMarkers() {
    let Doc =
        Document(r#"**内存** - 总 156 GiB，可用 ***62 GiB***，~~旧~~，`**原文**`，\*字面\*。"#);
    assert_eq!(
        Doc.Unstyled(),
        "内存 - 总 156 GiB，可用 62 GiB，旧，**原文**，*字面*。"
    );
    for (Value, Expected) in [
        ("内存", Modifier::BOLD),
        ("62 GiB", Modifier::BOLD | Modifier::ITALIC),
        ("旧", Modifier::CROSSED_OUT),
        ("**原文**", Modifier::empty()),
    ] {
        let Span = Doc.Rows[0].iter().find(|Span| Span.Text == Value).unwrap();
        assert_eq!(Style(Span.Role).add_modifier, Expected);
    }
}

#[test]
fn NestedBlocksReferencesAndCodeUseTheirOwnSyntax() {
    let Doc = Document(
        "# 标题\n\n> 3. [x] item\n>    - [ ] 子项\n\n~~~rs\n**literal**\n\n    end\n~~~\n\n[站点][r] ![星图](map.png) [^n]\n\n[r]: https://example.org\n\n[^n]: note\n\n---",
    );
    let Body = Doc.Unstyled();
    for Row in [
        "标题",
        "│ 3. ☑ item",
        "│    • ☐ 子项",
        "  **literal**",
        "      end",
        "站点 (https://example.org) 星图 (map.png) [n]",
        "[n] note",
        "────────",
    ] {
        assert!(Body.contains(Row), "{Row} in {Body}");
    }
}

#[test]
fn TablesAlignWideCellsAndRetainInlineFormattingAndSafety() {
    let Doc = Document(
        "| 项目 | 数量 |\n| :--- | ---: |\n| GPU | **2** |\n| 内存 | 62 |\n\n<div>raw</div>\n\nX\u{1b}[31m",
    );
    let Body = Doc.Unstyled();
    assert!(Body.contains("GPU  │    2"), "{Body}");
    assert!(Body.contains("内存 │   62"), "{Body}");
    assert!(Body.contains("<div>raw</div>") && Body.contains("X�[31m"));
    assert!(!Body.contains('\u{1b}'));
    assert!(
        Doc.Reflow(8)
            .iter()
            .all(|Row| crate::Present::Width(Row) <= 8)
    );
}

#[test]
fn QuoteAndListIndentContinueOnWrappedChineseLines() {
    let Doc = Document("> - 一二三四五六");
    let Wrapped = Doc.Reflow(10);
    let Plain: Vec<String> = Wrapped
        .iter()
        .map(|R| R.iter().map(|S| S.Text.as_str()).collect())
        .collect();
    assert_eq!(Plain, ["│ • 一二三", "│   四五六"]);
}

#[test]
fn DefinitionsReferenceLinksAndIndentedCodeSurviveReflow() {
    let Doc = Document(
        "Heading\n=======\n\nTerm\n: definition\n\n### Code\n\n    x = '*literal*'\n\n<https://example.org>\n\n- first\n-",
    );
    let Plain = Doc.Unstyled();
    for Part in [
        "Heading",
        "Term\n· definition",
        "  x = '*literal*'",
        "https://example.org",
        "• first\n• ",
    ] {
        assert!(Plain.contains(Part), "{Part} in {Plain}");
    }
    assert_eq!(Plain.matches("https://example.org").count(), 1);
}

#[test]
fn ClosingDelimiterFormatsTheAccumulatedStream() {
    assert_eq!(Document("总数 **62").Unstyled(), "总数 **62");
    let Complete = Document("总数 **62 GiB**");
    assert_eq!(Complete.Unstyled(), "总数 62 GiB");
    let Quantity = Complete.Rows[0].last().unwrap();
    assert!(Style(Quantity.Role).add_modifier.contains(Modifier::BOLD));
}

#[test]
fn LongTableCellsWrapInsideTheirColumn() {
    let Wide = "界".repeat(30);
    let Doc = Document(&format!(
        "| 内容 | B |\n| --- | --- |\n| {Wide} | x |\n| end | y |"
    ));
    let Columns: Vec<_> = Doc
        .Rows
        .iter()
        .map(|Row| {
            let Separator = Row.iter().position(|Span| Span.Text == " │ ").unwrap();
            crate::Present::Width(&Row[..Separator])
        })
        .collect();
    assert_eq!(Columns, [48, 48, 48, 48]);
    assert_eq!(Doc.Unstyled().matches('界').count(), 30);
}
