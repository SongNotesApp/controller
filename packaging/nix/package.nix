# SongNotes controller from the GitHub release tarball (prebuilt, no Rust), patched for Nix.
# `desktop = true` keeps the desktop entry and icons; `false` is the standalone form with only bin/songnotes-controller.
{ lib, stdenv, fetchurl, autoPatchelfHook, makeWrapper
, libxkbcommon, libxcb, libX11, wayland, vulkan-loader, fontconfig, freetype, zlib, alsa-lib, pipewire, desktop ? true }:

let
  release = lib.importJSON ./release.json;
  src = release.${stdenv.hostPlatform.system} or (throw "songnotes-controller: no release for ${stdenv.hostPlatform.system}");
in
stdenv.mkDerivation {
  pname = if desktop then "songnotes-controller" else "songnotes-controller-standalone";
  inherit (release) version;

  src = fetchurl { inherit (src) url sha256; };

  nativeBuildInputs = [ autoPatchelfHook makeWrapper ];
  buildInputs = [ libxkbcommon libxcb libX11 wayland fontconfig freetype zlib alsa-lib pipewire stdenv.cc.cc.lib ];

  dontConfigure = true;
  dontBuild = true;

  installPhase = ''
    runHook preInstall
    install -Dm755 bin/songnotes-controller $out/bin/songnotes-controller
    install -Dm644 LICENSE $out/share/licenses/songnotes-controller/LICENSE
  '' + lib.optionalString desktop ''
    cp -a share/applications share/icons $out/share/
  '' + ''
    runHook postInstall
  '';

  # GPUI loads Vulkan, Wayland and xkbcommon at run time (dlopen).
  postFixup = ''
    wrapProgram $out/bin/songnotes-controller --prefix LD_LIBRARY_PATH : ${lib.makeLibraryPath [ vulkan-loader wayland libxkbcommon libX11 libxcb ]}
  '';

  meta = {
    description = "Route, mix and arrange audio across your SongNotes stage apps, desktop app";
    homepage = "https://songnotes.weirdbrains.com";
    license = lib.licenses.bsd3;
    platforms = [ "x86_64-linux" ];
    mainProgram = "songnotes-controller";
    sourceProvenance = [ lib.sourceTypes.binaryNativeCode ];
  };
}
