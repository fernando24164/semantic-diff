# Reproducible terminal recording for the README demo.
# Requires https://github.com/charmbracelet/vhs:
#   vhs docs/demo.tape     # writes docs/demo.gif
Output docs/demo.gif

Set Shell "bash"
Set FontSize 15
Set Width 1100
Set Height 700

Type "rm -rf /tmp/semd-demo && mkdir -p /tmp/semd-demo && cd /tmp/semd-demo"
Enter
Type "git init -q && git config user.email demo@semd && git config user.name demo"
Enter
Type "printf 'fn parse_jwt() {\n    let token = \"a\";\n    check(token);\n}\n' > auth.rs"
Enter
Type "git add . && git commit -qm base"
Enter
Type "printf 'fn parse_token() {\n    let token = \"a\";\n    check(token);\n}\n' > session.rs && rm auth.rs"
Enter
Type "semd --theme mono"
Enter
Sleep 4s
