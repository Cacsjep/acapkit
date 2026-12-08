# Run by "build" inside the build container, with PKG and TARGET set, after the binary is built.
# Appends to /tmp/stage/LICENSE the licence of everything else that is inside the binary: the
# crates it was built from and Rust's own library. Their licences ask for that notice in every copy.
OUT=/tmp/stage/LICENSE
cp "$OUT" /tmp/own-licence
LINE='------------------------------------------------------------------------'
COUNT=0
{
  printf '\n\n%s\n' "$LINE"
  echo 'This package also contains the following software. Each part is under its own'
  echo 'licence, which follows its name.'
  cargo tree -p "$PKG" --target "$TARGET" --features embed -e normal --prefix none --format '{p}|{l}' --offline | sed 's/ (\*)$//' | sort -u > /tmp/crates.txt
  : > /tmp/local.txt
  while IFS='|' read -r what licence; do
    name=${what%% *}
    rest=${what#* }
    version=${rest%% *}
    version=${version#v}
    case "$what" in
      *' ('/*')')
        # A crate of the project or of the kit: the nearest LICENSE above it.
        dir=${what##* (}
        dir=${dir%)}
        while [ "$dir" != / ] && [ ! -f "$dir/LICENSE" ]; do dir=$(dirname "$dir"); done
        if [ -f "$dir/LICENSE" ] && ! cmp -s "$dir/LICENSE" /tmp/own-licence; then echo "$dir/LICENSE|$name" >> /tmp/local.txt; fi
        continue;;
    esac
    dir=$(ls -d "$CARGO_HOME"/registry/src/*/"$name-$version" 2>/dev/null | head -1)
    COUNT=$((COUNT + 1))
    printf '\n%s\n%s %s (%s)\n%s\n' "$LINE" "$name" "$version" "$licence" "$LINE"
    found=0
    for file in "$dir"/LICEN[SC]E* "$dir"/COPYING* "$dir"/NOTICE* "$dir"/COPYRIGHT*; do
      [ -f "$file" ] || continue
      found=1
      printf '\n[%s]\n\n' "$(basename "$file")"
      cat "$file"
    done
    if [ $found = 0 ]; then
      printf '\nThe crate brings no licence file. Its licence is: %s. Source: https://crates.io/crates/%s\n' "$licence" "$name"
      echo "warning: the crate $name $version brings no licence file; the package names its licence ($licence) only" >&2
    fi
  done < /tmp/crates.txt
  # The crates of the kit (and other local ones) by licence file, each file once.
  for file in $(cut -d'|' -f1 /tmp/local.txt | sort -u); do
    names=$(grep -F "$file|" /tmp/local.txt | cut -d'|' -f2 | sort -u | tr '\n' ' ')
    COUNT=$((COUNT + 1))
    printf '\n%s\n%s\n%s\n\n' "$LINE" "$names" "$LINE"
    cat "$file"
  done
  printf '\n%s\nThe Rust standard library (MIT OR Apache-2.0)\nCopyright (c) The Rust Project Contributors. Source: https://github.com/rust-lang/rust\n%s\n' "$LINE" "$LINE"
  DOC="$(rustc --print sysroot)/share/doc/rust"
  found=0
  for file in "$DOC/LICENSE-MIT" "$DOC/COPYRIGHT"; do
    [ -f "$file" ] || continue
    found=1
    printf '\n[%s]\n\n' "$(basename "$file")"
    cat "$file"
  done
  if [ $found = 0 ]; then
    printf '\nUsed under the MIT licence, whose text is the one printed above for a crate under MIT,\nwith the copyright line of this part. The files: LICENSE-MIT and COPYRIGHT in the source.\n'
  fi
} >> "$OUT"
echo "== licence notices in the package: $COUNT part(s) beside the app, and Rust's library" >&2
