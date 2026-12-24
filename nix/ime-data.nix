# What subline-ime reads from share/subline/ime: mozc's conversion server by itself, librime, and
# the rime schemas compiled ahead with the OpenCC files of the library that reads them.
{
  lib,
  runCommand,
  removeReferencesTo,
  mozc,
  librime,
  rime-data,
  opencc,
  xdg-utils,
}:

let
  schemas = [
    "luna_pinyin_simp"
    "luna_pinyin_tw"
    "bopomofo_tw"
    "cangjie5"
    "jyut6ping3"
  ];
in
runCommand "subline-ime-data"
  {
    nativeBuildInputs = [
      librime
      removeReferencesTo
    ];
    # The server alone: Qt and the browser opener are of mozc's own windows.
    disallowedReferences = [
      mozc
      rime-data
      xdg-utils
    ];
    passthru = { inherit schemas; };
    meta.license = with lib.licenses; [
      bsd3
      lgpl3Only
      cc-by-40
      cc-by-sa-30
      odbl
      asl20
    ];
  }
  ''
    data=$out/share/subline/ime
    mkdir -p $data/rime/opencc
    install -m755 ${mozc}/lib/mozc/mozc_server $data/mozc_server
    remove-references-to -t ${mozc} -t ${xdg-utils} $data/mozc_server
    ln -s ${lib.getLib librime}/lib/librime.so.1 $data/librime.so.1

    cp -r ${rime-data}/share/rime-data src
    chmod -R u+w src
    printf 'patch:\n  schema_list:\n' > src/default.custom.yaml
    printf '    - {schema: %s}\n' ${toString schemas} >> src/default.custom.yaml
    # nixpkgs has no loengfan dictionary, which only the lookup by character halves reads.
    printf 'patch:\n  schema/dependencies: [luna_pinyin, stroke, cangjie5]\n' > src/jyut6ping3.custom.yaml
    rime_deployer --build src src build
    install -m644 -t $data/rime/build -D build/*.schema.yaml build/*.bin

    # Each conversion the schemas name, with the dictionaries it names.
    # Not Cantonese's emoji, which no schema offers here.
    for config in $(sed -n 's/^ *opencc_config: *"\?\([a-z0-9_]*\.json\)"\?$/\1/p' build/*.schema.yaml | sort -u | grep -v '^emoji'); do
      for from in src/opencc ${lib.getLib opencc}/share/opencc; do
        [ -e $from/$config ] || continue
        install -m644 -t $data/rime/opencc $from/$config
        for file in $(sed -n 's/.*"file": *"\([^"]*\)".*/\1/p' $from/$config); do
          for has in src/opencc ${lib.getLib opencc}/share/opencc; do
            [ ! -e $has/$file ] || install -m644 -t $data/rime/opencc $has/$file
          done
        done
        break
      done
    done

    for schema in ${toString schemas}; do
      test -e $data/rime/build/$schema.schema.yaml
    done
    test -e $data/rime/opencc/t2s.json
  ''
