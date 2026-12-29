cask "bytetrim" do
  version "1.0.2"
  sha256 "c63e5ad8cdc56b4759bdab6dff077abbf18d2f55f03df6acea2f34cf5bed00a6"

  url "https://github.com/Enderman9990/bytetrim/releases/download/v#{version}/ByteTrim_#{version}_aarch64.dmg"
  name "ByteTrim"
  desc "Media compressor and privacy metadata wiper"
  homepage "https://github.com/Enderman9990/bytetrim"

  depends_on arch: :arm64

  app "ByteTrim.app"
end
