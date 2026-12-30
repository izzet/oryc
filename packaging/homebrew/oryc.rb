cask "oryc" do
  arch arm: "arm64", intel: "x64"

  version "__VERSION__"
  sha256 arm:   "__SHA256_ARM64__",
         intel: "__SHA256_X64__"

  url "https://github.com/izzet/oryc/releases/download/v#{version}/Oryc-macos-#{arch}.dmg"
  name "Oryc"
  desc "You and your agent, on the same page"
  homepage "https://oryc.app/"

  depends_on macos: ">= :monterey"

  app "Oryc.app"
  binary "#{appdir}/Oryc.app/Contents/MacOS/oryc"

  caveats <<~EOS
    Oryc is not notarized yet. If macOS blocks launching it, run:
      xattr -cr "#{appdir}/Oryc.app"

    To start the SSH bridge automatically at login:
      oryc bridge autostart on
  EOS

  zap trash: [
    "~/Library/Application Support/Oryc",
    "~/Library/LaunchAgents/app.oryc.bridge.plist",
  ]
end
