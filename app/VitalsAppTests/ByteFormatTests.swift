import XCTest
@testable import VitalsApp

final class ByteFormatTests: XCTestCase {
    func testFormatsGigabytesWithOneDecimal() {
        XCTAssertEqual(ByteFormat.gb(5 * Fixtures.gib / 2), "2.5 GB")
    }

    func testGrowthCarriesASign() {
        XCTAssertEqual(ByteFormat.growth(Int64(3 * Fixtures.gib)), "+3.0 GB")
        XCTAssertEqual(ByteFormat.growth(-Int64(Fixtures.gib)), "−1.0 GB")
    }

    /// A few megabytes up or down is noise, not a trend.
    func testSmallChangesReadAsSteady() {
        XCTAssertEqual(ByteFormat.growth(10 * 1024 * 1024), "steady")
        XCTAssertEqual(ByteFormat.growth(-10 * 1024 * 1024), "steady")
    }

    func testUnknownGrowthIsADash() {
        XCTAssertEqual(ByteFormat.growth(nil), "–")
    }
}
