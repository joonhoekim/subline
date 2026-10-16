{
  lib,
  rustPlatform,
  fetchurl,
  linkFarm,
  makeWrapper,
  onnxruntime,
  subline,
}:

let
  # Supertone/supertonic-3 on Hugging Face; the weights are OpenRAIL-M.
  rev = "3cadd1ee6394adea1bd021217a0e650ede09a323";
  files = {
    "onnx/duration_predictor.onnx" = "sha256-w+uRQU1f+KeiObf+njTn4r+KgUDYN1/7FHGLHGOTJds=";
    "onnx/text_encoder.onnx" = "sha256-x779XqjDEZdp6KbBSGxO3Go7yDZcZ2IciBu7d0uZAv8=";
    "onnx/tts.json" = "sha256-QgeNOu8c1Dq0MCHzxU9H0tdc60519ifxGIkBKLBqDQk=";
    "onnx/unicode_indexer.json" = "sha256-m/c0bkOIOoH4ZFyBIk94bUPFtX82QfbnZxp9bEk8sk8=";
    "onnx/vector_estimator.onnx" = "sha256-iDrIaOoCde8OmRUk3GTxazwDdu/XwyCva1P1t4DXxhw=";
    "onnx/vocoder.onnx" = "sha256-CF3nbdjo1YNtbKZoJmAfYVk5IY+Q5Rn3DuijbtKkxLo=";
    "voice_styles/F1.json" = "sha256-u97G7gAjHCx0KtBUg99TNMqztS/aO6OOagcFnEVj28I=";
    "voice_styles/F2.json" = "sha256-fHIsanJwexp38DXWfw0TUboYdzjgb3aD6McrHfNHf8Y=";
    "voice_styles/F3.json" = "sha256-EvbvJXO6ot76ESgGnLWfID46tnySr3e0Lfig46L3xqs=";
    "voice_styles/F4.json" = "sha256-wvp2TBIlp238Pixz6KpPcNnuSHk4YOs0wpX/8BwuAys=";
    "voice_styles/F5.json" = "sha256-RZZuczFkFWJs9Bp9HG87THDbwbor7lwZeO8M4zJE/I0=";
    "voice_styles/M1.json" = "sha256-41YEaH9dI2lLjpFZOpPuwOTspsCwK7jtaROasuprCls=";
    "voice_styles/M2.json" = "sha256-t2y/YrrHB8cQzwrlq6XjHuoaYzmpc0v64zq5hJlTSlA=";
    "voice_styles/M3.json" = "sha256-6hrDXMuRsNfsrVM6L70O7BDJFRPYlR47Jfu6mZVOFZs=";
    "voice_styles/M4.json" = "sha256-yo7vrU/NmJyTeQMv8+UHOK3FR+614iG4JZOm17O6wwM=";
    "voice_styles/M5.json" = "sha256-3SK5J0AxQyH4rhHF6H+N1g0GDxXdOmMrWt939HH3evI=";
  };
  data = linkFarm "supertonic-3" (
    lib.mapAttrsToList (name: hash: {
      name = "supertonic-3/${name}";
      path = fetchurl {
        url = "https://huggingface.co/Supertone/supertonic-3/resolve/${rev}/${name}";
        inherit hash;
      };
    }) files
  );
in
rustPlatform.buildRustPackage {
  pname = "subline-tts";
  inherit (subline) version src cargoDeps;

  # Without QNN_SDK_ROOT the crate has no HTP backend, so this is the CPU build.
  cargoBuildFlags = [ "-p" "subline-voice" ];
  cargoTestFlags = [ "-p" "subline-voice" ];

  nativeBuildInputs = [ makeWrapper ];

  postFixup = ''
    wrapProgram $out/bin/subline-tts \
      --set-default ORT_DYLIB_PATH ${onnxruntime}/lib/libonnxruntime.so \
      --set-default SUBLINE_VOICE_DIR ${data}
  '';

  passthru = { inherit data; };

  meta = {
    description = "Offline speech (Supertonic 3) for nautice's TTS command";
    homepage = "https://github.com/joonhoekim/subline";
    license = lib.licenses.gpl3Plus;
    platforms = lib.platforms.linux;
    mainProgram = "subline-tts";
  };
}
