import XCTest

@testable import NeverlightMail

final class MarkdownBlocksTests: XCTestCase {
    func testParagraphsSplitOnBlankLinesAndKeepLineBreaks() {
        XCTAssertEqual(
            MarkdownBlocks.parse("Line one\nLine two\n\nNext"),
            [.paragraph("Line one\nLine two"), .paragraph("Next")]
        )
    }

    func testHardBreakMarkersAreDropped() {
        XCTAssertEqual(
            MarkdownBlocks.parse("**Bill to:** Alice  \n**Date:** Feb 23\\"),
            [.paragraph("**Bill to:** Alice\n**Date:** Feb 23")]
        )
    }

    func testHeadingsAndRules() {
        XCTAssertEqual(
            MarkdownBlocks.parse("Your invoice\n==========\n\n---\n\n## Totals"),
            [.heading(level: 1, text: "Your invoice"), .rule, .heading(level: 2, text: "Totals")]
        )
    }

    func testDashesUnderTextAreARuleNotAHeading() {
        XCTAssertEqual(
            MarkdownBlocks.parse("Thanks\n---"),
            [.paragraph("Thanks"), .rule]
        )
    }

    func testSignatureDelimiterStaysText() {
        XCTAssertEqual(MarkdownBlocks.parse("Cheers\n--\nJason"), [.paragraph("Cheers\n--\nJason")])
    }

    func testListsQuotesAndCode() {
        XCTAssertEqual(
            MarkdownBlocks.parse("* One\n  * Nested\n2. Two\n\n> quoted\n> more\n\n```\nlet x = 1\n```"),
            [
                .listItem(depth: 0, marker: "•", text: "One"),
                .listItem(depth: 1, marker: "•", text: "Nested"),
                .listItem(depth: 0, marker: "2.", text: "Two"),
                .quote("quoted\nmore"),
                .code("let x = 1"),
            ]
        )
    }

    func testHashWithoutSpaceIsText() {
        XCTAssertEqual(MarkdownBlocks.parse("#hashtag"), [.paragraph("#hashtag")])
    }
}

final class MarkdownBodyRenderTests: XCTestCase {
    func testBlocksJoinIntoOneSelectableText() {
        let text = MarkdownBody.render(
            MarkdownBlocks.parse("Intro **bold**\n\n* One\n* Two\n\n---\n\n> quoted")
        )
        XCTAssertEqual(
            String(text.characters),
            "Intro bold\n\n• One\n• Two\n\n" + String(repeating: "─", count: 20) + "\n\n▎ quoted"
        )
    }
}
