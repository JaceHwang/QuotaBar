import Foundation

public enum ProductLinks {
    private struct ConstantsDTO: Decodable {
        let officialWebsite: String
        let officialWebsiteDisplay: String
        let repository: String
        let repositoryDisplay: String
        let issues: String
        let updateFeedEndpoint: String
        let tiboProfileUrl: String
    }

    private static let constants: ConstantsDTO = {
        (try? RustFFI.invokeNoArgs("compat.constants", as: ConstantsDTO.self))
            ?? ConstantsDTO(
                officialWebsite: "https://jacehwang.github.io/QuotaBar/",
                officialWebsiteDisplay: "jacehwang.github.io/QuotaBar",
                repository: "https://github.com/JaceHwang/QuotaBar",
                repositoryDisplay: "github.com/JaceHwang/QuotaBar",
                issues: "https://github.com/JaceHwang/QuotaBar/issues",
                updateFeedEndpoint: "https://jacehwang.github.io/QuotaBar/updates.json",
                tiboProfileUrl: "https://x.com/thsottiaux"
            )
    }()

    public static let officialWebsite = URL(string: constants.officialWebsite)!
    public static let officialWebsiteDisplay = constants.officialWebsiteDisplay
    public static let repository = URL(string: constants.repository)!
    public static let repositoryDisplay = constants.repositoryDisplay
    public static let issues = URL(string: constants.issues)!
    static let updateFeedEndpoint = URL(string: constants.updateFeedEndpoint)!
    static let tiboProfileURL = URL(string: constants.tiboProfileUrl)!
}
