import Foundation

#if os(macOS)
import AppKit
#else
import UIKit
#endif

extension MailState {
    nonisolated static func convertAccounts(_ list: FfiAccountList) -> [AccountInfo] {
        var result: [AccountInfo] = []
        for i in 0..<list.account_count() {
            if let acct = list.account_at(i) {
                result.append(
                    AccountInfo(
                        id: acct.id.toString(),
                        label: acct.label.toString(),
                        jmapUrl: acct.jmap_url.toString(),
                        username: acct.username.toString(),
                        email: acct.email.toString()
                    ))
            }
        }
        return result
    }

    nonisolated static func convertFolders(_ list: FfiFolderList, accountId: String) -> [FolderInfo] {
        MailStore.convertFolders(list, accountId: accountId)
    }

    nonisolated static func convertBody(_ result: MailStoreBodyPayload) -> MessageBody {
        var attachments: [AttachmentInfo] = []
        for info in result.attachments {
            var image: PlatformImage?
            if info.isImage {
                #if os(macOS)
                image = NSImage(data: info.data)
                #else
                image = UIImage(data: info.data)
                #endif
            }

            attachments.append(
                AttachmentInfo(
                    id: info.id,
                    filename: info.filename,
                    mimeType: info.mimeType,
                    dataSize: info.dataSize,
                    isImage: info.isImage,
                    image: image,
                    data: info.data
                ))
        }

        return MessageBody(
            markdown: result.markdown,
            plain: result.plain,
            attachments: attachments
        )
    }
}
