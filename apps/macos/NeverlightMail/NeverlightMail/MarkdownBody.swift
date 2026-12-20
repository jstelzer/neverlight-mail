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

/// A message body drawn from its markdown blocks: headings, rules, lists
/// and quotes are styled instead of showing their syntax. The blocks are
/// joined into one Text, so a selection can run across paragraphs.
struct MarkdownBody: View {
    private let text: AttributedString
    /// A followed `mailto:` link: compose, here (#330).
    private let onMail: (URL) -> Void

    init(markdown: String, onMail: @escaping (URL) -> Void) {
        text = Self.render(MarkdownBlocks.parse(markdown))
        self.onMail = onMail
    }

    var body: some View {
        Text(text)
            .textSelection(.enabled)
            .frame(maxWidth: .infinity, alignment: .leading)
            // Core's markdown links to the web and mail only; this is the
            // check at the click (#281). Mail opens compose (#330).
            .environment(
                \.openURL,
                OpenURLAction { url in
                    guard MessageLinks.followable(url) else { return .discarded }
                    guard MessageLinks.isMail(url) else { return .systemAction }
                    onMail(url)
                    return .handled
                })
    }

    // Attributes are set by key type: the `text.font = …` shorthand forms a
    // key path that Swift 6 rejects as non-Sendable.
    private typealias FontKey = AttributeScopes.SwiftUIAttributes.FontAttribute
    private typealias ColorKey = AttributeScopes.SwiftUIAttributes.ForegroundColorAttribute

    /// Characters drawn for a rule.
    private static let ruleWidth = 20

    static func render(_ blocks: [MarkdownBlock]) -> AttributedString {
        var out = AttributedString()
        for (index, block) in blocks.enumerated() {
            if index > 0 {
                // Consecutive list items sit on adjacent lines; other blocks
                // are separated by a blank line.
                let bothItems = isListItem(blocks[index - 1]) && isListItem(block)
                out += AttributedString(bothItems ? "\n" : "\n\n")
            }
            out += render(block)
        }
        return out
    }

    private static func isListItem(_ block: MarkdownBlock) -> Bool {
        if case .listItem = block { return true }
        return false
    }

    private static func render(_ block: MarkdownBlock) -> AttributedString {
        switch block {
        case .paragraph(let text):
            return inline(text)
        case .heading(let level, let text):
            var heading = inline(text)
            let font: Font = level == 1 ? .title2 : level == 2 ? .title3 : .headline
            heading[FontKey.self] = font.weight(.semibold)
            return heading
        case .rule:
            var rule = AttributedString(String(repeating: "─", count: ruleWidth))
            rule[ColorKey.self] = .secondary
            return rule
        case .quote(let text):
            var quote = AttributedString()
            for (index, line) in text.components(separatedBy: "\n").enumerated() {
                if index > 0 { quote += AttributedString("\n") }
                var bar = AttributedString("▎ ")
                bar[ColorKey.self] = .secondary
                var body = inline(line)
                body[ColorKey.self] = .secondary
                quote += bar + body
            }
            return quote
        case .listItem(let depth, let marker, let text):
            var prefix = AttributedString(String(repeating: "    ", count: depth) + marker + " ")
            prefix[ColorKey.self] = .secondary
            return prefix + inline(text)
        case .code(let text):
            var code = AttributedString(text)
            code[FontKey.self] = .system(.body, design: .monospaced)
            return code
        }
    }

    /// Inline markdown (bold, italics, links, code), keeping line breaks.
    /// Text that doesn't parse shows as written.
    private static func inline(_ text: String) -> AttributedString {
        let options = AttributedString.MarkdownParsingOptions(
            interpretedSyntax: .inlineOnlyPreservingWhitespace,
            failurePolicy: .returnPartiallyParsedIfPossible
        )
        return (try? AttributedString(markdown: text, options: options)) ?? AttributedString(text)
    }
}
