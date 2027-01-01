package dengjen

import (
	"go/ast"
	"go/parser"
	"go/token"
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
	"slices"
	"strings"
	"testing"
)

// The publish workflow does not copy dengjen.go: it generates the cgo directives.
const repositoryOnlyFile = "dengjen.go"

func firstSubmatch(t *testing.T, path, pattern string) string {
	t.Helper()
	content, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	match := regexp.MustCompile(pattern).FindSubmatch(content)
	if match == nil {
		t.Fatalf("%s: nothing matches %q", path, pattern)
	}
	return string(match[1])
}

const publishWorkflow = "../../.github/workflows/publish-go.yaml"

// requireCopied fails for each non-test source matching pattern that the workflow's copy
// loop, found by loopPattern, does not list.
func requireCopied(t *testing.T, pattern, loopPattern string) {
	t.Helper()
	copied := strings.Fields(firstSubmatch(t, publishWorkflow, loopPattern))
	sources, err := filepath.Glob(pattern)
	if err != nil {
		t.Fatal(err)
	}
	for _, source := range sources {
		name := filepath.Base(source)
		if name == repositoryOnlyFile || strings.HasSuffix(name, "_test.go") {
			continue
		}
		if !slices.Contains(copied, name) {
			t.Errorf("publish-go.yaml does not copy %s", source)
		}
	}
}

func TestPublishedModuleCopiesEverySourceFile(t *testing.T) {
	requireCopied(t, "*.go", `for f in ([^;]*voice\.go[^;]*); do`)
}

func TestPublishedSttPackageCopiesEverySourceFile(t *testing.T) {
	requireCopied(t, "stt/*.go", `for f in ([^;]*recognizer\.go); do\s+cp "dengjen/bindings/go/stt/`)
}

const dataDirectoryProbe = `package dengjen

import (
	"fmt"
	"os"
	"testing"
)

func TestProbe(t *testing.T) {
	fmt.Printf("directory=[%s]\n", os.Getenv("DENGJEN_ESPEAKNG_DATA_DIRECTORY"))
}
`

func writeFile(t *testing.T, path, content string) {
	t.Helper()
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(path, []byte(content), 0o644); err != nil {
		t.Fatal(err)
	}
}

// moduleWithGeneratedDataFiles returns a module that holds the data directory code which the
// publish workflow generates, and a probe that prints the directory.
func moduleWithGeneratedDataFiles(t *testing.T) string {
	t.Helper()
	module, err := filepath.EvalSymlinks(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	for _, name := range []string{"espeak_dir.go", "espeak_data.go"} {
		pattern := `(?s)cat > "\$dst/` + regexp.QuoteMeta(name) + `" <<'EOF'\n(.*?\n) {10}EOF\n`
		script := firstSubmatch(t, publishWorkflow, pattern)
		writeFile(t, filepath.Join(module, name), strings.ReplaceAll(script, "\n"+strings.Repeat(" ", 10), "\n")[10:])
	}
	writeFile(t, filepath.Join(module, "go.mod"), "module probe\n\ngo "+firstSubmatch(t, "go.mod", `(?m)^go (\S+)$`)+"\n")
	writeFile(t, filepath.Join(module, "probe_test.go"), dataDirectoryProbe)
	return module
}

func directorySeenBy(t *testing.T, module, value string) string {
	t.Helper()
	command := exec.Command("go", "test", "-count=1", "-v", ".")
	command.Dir = module
	command.Env = append(os.Environ(), "PWD="+module, "GOWORK=off", "GOFLAGS=", "DENGJEN_ESPEAKNG_DATA_DIRECTORY="+value)
	output, err := command.CombinedOutput()
	if err != nil {
		t.Fatalf("%v\n%s", err, output)
	}
	match := regexp.MustCompile(`directory=\[(.*)\]`).FindSubmatch(output)
	if match == nil {
		t.Fatalf("the probe printed no directory:\n%s", output)
	}
	return string(match[1])
}

func TestPublishedModuleSelectsTheDirectoryThatHoldsItsData(t *testing.T) {
	module := moduleWithGeneratedDataFiles(t)
	if got := directorySeenBy(t, module, ""); got != "" {
		t.Errorf("without bundled data: got %q, want no directory", got)
	}
	writeFile(t, filepath.Join(module, "espeak-ng-data", "phontab"), "")
	if got := directorySeenBy(t, module, ""); filepath.Clean(got) != module {
		t.Errorf("with bundled data: got %q, want %q", got, module)
	}
	if got := directorySeenBy(t, module, "elsewhere"); got != "elsewhere" {
		t.Errorf("with a directory from the user: got %q", got)
	}
}

func TestRepositoryOnlyFileDeclaresNothing(t *testing.T) {
	file, err := parser.ParseFile(token.NewFileSet(), repositoryOnlyFile, nil, 0)
	if err != nil {
		t.Fatal(err)
	}
	for _, decl := range file.Decls {
		if general, ok := decl.(*ast.GenDecl); !ok || general.Tok != token.IMPORT {
			t.Fatalf("%s is not published, so it must declare nothing", repositoryOnlyFile)
		}
	}
}

func TestPublishedModuleDeclaresTheTestedGoVersion(t *testing.T) {
	tested := firstSubmatch(t, "go.mod", `(?m)^go (\S+)$`)
	published := firstSubmatch(t, publishWorkflow, `module \$\{STEPS_VERSION_OUTPUTS_MODULE_PATH\}\s+go (\S+)`)
	if published != tested {
		t.Errorf("published go.mod declares go %s, the tests use go %s", published, tested)
	}
}
