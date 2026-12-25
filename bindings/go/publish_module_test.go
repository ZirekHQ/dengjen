package dengjen

import (
	"go/ast"
	"go/parser"
	"go/token"
	"os"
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
