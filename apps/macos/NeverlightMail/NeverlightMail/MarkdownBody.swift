import SwiftUI

/// One block of a message body's markdown.
enum MarkdownBlock: Equatable {
    case paragraph(String)
    case heading(level: Int, text: String)
    case rule
    case quote(String)
    case listItem(depth: Int, marker: String, text: String)
    case code(String)
}

/// Splits a body into blocks for display. Covers the markdown html-safe-md
/// emits (paragraphs, ATX and `===` headings, rules, lists, quotes, fenced
/// code). Plain-text bodies come through here too, so line breaks inside a
/// paragraph are kept rather than joined, as markdown would.
enum MarkdownBlocks {
    static func parse(_ markdown: String) -> [MarkdownBlock] {
        var blocks: [MarkdownBlock] = []
        var paragraph: [String] = []
        var quote: [String] = []
        var code: [String]?

        func flushParagraph() {
            guard !paragraph.isEmpty else { return }
            blocks.append(.paragraph(paragraph.joined(separator: "\n")))
            paragraph = []
        }
        func flushQuote() {
            guard !quote.isEmpty else { return }
            blocks.append(.quote(quote.joined(separator: "\n")))
            quote = []
        }

        for rawLine in markdown.components(separatedBy: "\n") {
            let line = stripHardBreak(rawLine)
            let trimmed = line.trimmingCharacters(in: .whitespaces)

            if var open = code {
                if trimmed.hasPrefix("```") {
                    blocks.append(.code(open.joined(separator: "\n")))
                    code = nil
                } else {
                    open.append(rawLine)
                    code = open
                }
                continue
            }
            if trimmed.hasPrefix("```") {
                flushParagraph()
                flushQuote()
                code = []
                continue
            }
            if trimmed.isEmpty {
                flushParagraph()
                flushQuote()
                continue
            }
            if trimmed.hasPrefix(">") {
                flushParagraph()
                quote.append(String(trimmed.dropFirst()).trimmingCharacters(in: .whitespaces))
                continue
            }
            flushQuote()

            // `===` under a line of text makes it a heading.
            if isRun(trimmed, of: "="), let last = paragraph.popLast() {
                flushParagraph()
                blocks.append(.heading(level: 1, text: last))
                continue
            }
            if isRule(trimmed) {
                flushParagraph()
                blocks.append(.rule)
                continue
            }
            if let heading = atxHeading(trimmed) {
                flushParagraph()
                blocks.append(heading)
                continue
            }
            if let item = listItem(line) {
                flushParagraph()
                blocks.append(item)
                continue
            }
            paragraph.append(trimmed)
        }
        if let open = code {
            blocks.append(.code(open.joined(separator: "\n")))
        }
        flushParagraph()
        flushQuote()
        return blocks
    }

    /// Drop a markdown hard break (trailing two spaces or a backslash): the
    /// line break itself is kept anyway.
    private static func stripHardBreak(_ line: String) -> String {
        var line = line
        while line.last == " " || line.last == "\t" { line.removeLast() }
        if line.hasSuffix("\\") && !line.hasSuffix("\\\\") { line.removeLast() }
        return line
    }

    private static func isRun(_ line: String, of char: Character) -> Bool {
        line.count >= 3 && line.allSatisfy { $0 == char }
    }

    private static func isRule(_ line: String) -> Bool {
        let compact = line.filter { $0 != " " }
        return ["-", "*", "_"].contains { isRun(compact, of: Character($0)) }
    }

    private static func atxHeading(_ line: String) -> MarkdownBlock? {
        let hashes = line.prefix { $0 == "#" }.count
        guard (1...6).contains(hashes) else { return nil }
        let rest = line.dropFirst(hashes)
        guard rest.first == " " else { return nil }
        let text = rest.trimmingCharacters(in: .whitespaces)
            .trimmingCharacters(in: CharacterSet(charactersIn: "#"))
            .trimmingCharacters(in: .whitespaces)
        return .heading(level: hashes, text: text)
    }

    private static func listItem(_ line: String) -> MarkdownBlock? {
        let indent = line.prefix { $0 == " " }.count
        let rest = line.dropFirst(indent)
        let depth = indent / 2
        if let first = rest.first, "*-+".contains(first), rest.dropFirst().first == " " {
            return .listItem(depth: depth, marker: "•", text: String(rest.dropFirst(2)))
        }
        let digits = rest.prefix { $0.isNumber }
        let afterDigits = rest.dropFirst(digits.count)
        if !digits.isEmpty, afterDigits.hasPrefix(". ") {
            return .listItem(depth: depth, marker: "\(digits).", text: String(afterDigits.dropFirst(2)))
        }
        return nil
    }
}

/// A message body drawn block by block: headings, rules, lists and quotes
/// get real layout instead of showing their markdown syntax.
struct MarkdownBody: View {
    let blocks: [MarkdownBlock]

    init(markdown: String) {
        blocks = MarkdownBlocks.parse(markdown)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            ForEach(Array(blocks.enumerated()), id: \.offset) { _, block in
                view(for: block)
            }
        }
        .textSelection(.enabled)
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    @ViewBuilder
    private func view(for block: MarkdownBlock) -> some View {
        switch block {
        case .paragraph(let text):
            Text(inline(text))
        case .heading(let level, let text):
            Text(inline(text))
                .font(level == 1 ? .title2 : level == 2 ? .title3 : .headline)
                .fontWeight(.semibold)
        case .rule:
            Divider()
        case .quote(let text):
            Text(inline(text))
                .foregroundStyle(.secondary)
                .padding(.leading, 10)
                .overlay(alignment: .leading) {
                    Rectangle().fill(.quaternary).frame(width: 3)
                }
        case .listItem(let depth, let marker, let text):
            HStack(alignment: .firstTextBaseline, spacing: 6) {
                Text(marker).foregroundStyle(.secondary)
                Text(inline(text))
            }
            .padding(.leading, CGFloat(depth) * 16)
        case .code(let text):
            Text(text)
                .font(.system(.body, design: .monospaced))
                .padding(8)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(.quaternary.opacity(0.5), in: RoundedRectangle(cornerRadius: 6))
        }
    }

    /// Inline markdown (bold, italics, links, code), keeping line breaks.
    /// Text that doesn't parse shows as written.
    private func inline(_ text: String) -> AttributedString {
        let options = AttributedString.MarkdownParsingOptions(
            interpretedSyntax: .inlineOnlyPreservingWhitespace,
            failurePolicy: .returnPartiallyParsedIfPossible
        )
        return (try? AttributedString(markdown: text, options: options)) ?? AttributedString(text)
    }
}
