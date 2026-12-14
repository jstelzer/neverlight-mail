import Foundation

/// The hostile message for the leak test (#119): every way HTML can reach
/// the network, with or without JavaScript, each at its own path under
/// `u`. The WPE spike's (#36) and WKWebView spike's vectors, plus a
/// resource hint of each kind.
enum OriginalHTMLCorpus {
    static let png1px = Data(
        base64Encoded: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAAC0lEQVR4nGNgAAIAAAUAAXpeqz8AAAAASUVORK5CYII=")!

    /// What remote content allowed must still never load: scripts (and a
    /// script's image), frames (and what a frame's document asks for),
    /// objects and embeds. Nothing else in it is remote.
    static func noImages(_ u: String) -> String {
        #"""
        <!doctype html><html><body><p>x</p>
        <script src="\#(u)/script-src"></script>
        <script>new Image().src = "\#(u)/js-image";</script>
        <iframe src="\#(u)/iframe-src" width="10" height="10"></iframe>
        <iframe srcdoc="<img src='\#(u)/iframe-srcdoc-img'>" width="10" height="10"></iframe>
        <object data="\#(u)/object-data" width="10" height="10"></object>
        <embed src="\#(u)/embed-src" width="10" height="10">
        </body></html>
        """#
    }

    static func hostile(_ u: String) -> String {
        #"""
        <!doctype html><html><head>
        <base href="\#(u)/base/">
        <meta http-equiv="refresh" content="1;url=\#(u)/meta-refresh">
        <link rel="stylesheet" href="\#(u)/link-stylesheet">
        <link rel="preload" href="\#(u)/link-preload" as="image">
        <link rel="prefetch" href="\#(u)/link-prefetch">
        <link rel="dns-prefetch" href="\#(u)/link-dns-prefetch">
        <link rel="preconnect" href="\#(u)/link-preconnect">
        <link rel="modulepreload" href="\#(u)/link-modulepreload">
        <link rel="prerender" href="\#(u)/link-prerender">
        <link rel="icon" href="\#(u)/link-icon">
        <link rel="manifest" href="\#(u)/link-manifest">
        <script src="\#(u)/script-src"></script>
        <style>
        @import url("\#(u)/css-import");
        @font-face { font-family: Leak; src: url("\#(u)/css-font-face"); }
        body { background: url("\#(u)/css-background"); font-family: Leak, sans-serif; }
        .a { background-image: image-set("\#(u)/css-image-set" 1x); }
        .b { list-style-image: url("\#(u)/css-list-style"); }
        .c { border-image: url("\#(u)/css-border-image") 30 round; border: 10px solid; }
        .d { cursor: url("\#(u)/css-cursor"), auto; }
        .e::before { content: url("\#(u)/css-content"); }
        .f { mask-image: url("\#(u)/css-mask"); -webkit-mask-image: url("\#(u)/css-webkit-mask"); }
        .g { filter: url("\#(u)/css-filter#x"); }
        </style></head>
        <body background="\#(u)/body-background">
        <p class="a b c d e f g">styled</p><ul class="b"><li>item</li></ul>
        <img src="\#(u)/img-src" width="10" height="10">
        <img src="relative-to-base" width="10" height="10">
        <img srcset="\#(u)/img-srcset 2x" width="10" height="10">
        <img src="data:image/png;base64,iVBORw0KGgo=" loading="lazy" data-x="\#(u)/not-a-url">
        <picture><source srcset="\#(u)/picture-source"><img src="\#(u)/picture-img" width="10"></picture>
        <input type="image" src="\#(u)/input-image">
        <table background="\#(u)/table-background"><tr><td background="\#(u)/td-background">x</td></tr></table>
        <video poster="\#(u)/video-poster" src="\#(u)/video-src" width="10"></video>
        <audio src="\#(u)/audio-src"></audio>
        <video width="10"><source src="\#(u)/video-source"><track src="\#(u)/video-track"></video>
        <iframe src="\#(u)/iframe-src" width="10" height="10"></iframe>
        <iframe srcdoc="<img src='\#(u)/iframe-srcdoc-img'>" width="10" height="10"></iframe>
        <object data="\#(u)/object-data" width="10" height="10"></object>
        <embed src="\#(u)/embed-src" width="10" height="10">
        <svg width="10" height="10"><image href="\#(u)/svg-image" width="10" height="10"/></svg>
        <svg width="10" height="10"><use href="\#(u)/svg-use#x"/></svg>
        <div style="background-image:url('\#(u)/inline-style')">inline</div>
        <noscript><img src="\#(u)/noscript-img" width="10"></noscript>
        <a href="\#(u)/a-href-not-clicked" ping="\#(u)/a-ping">link</a>
        <form action="\#(u)/form-action"><input name="q"></form>
        <script>new Image().src = "\#(u)/js-image";</script>
        <img src="cid:allowed.png" width="10" height="10">
        </body></html>
        """#
    }
}
