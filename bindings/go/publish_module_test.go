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

func TestPublishedModuleCopiesEverySourceFile(t *testing.T) {
	copied := strings.Fields(firstSubmatch(t, publishWorkflow, `for f in ([^;]*voice\.go[^;]*); do`))
	sources, err := filepath.Glob("*.go")
	if err != nil {
		t.Fatal(err)
	}
	for _, source := range sources {
		if source == repositoryOnlyFile || strings.HasSuffix(source, "_test.go") {
			continue
		}
		if !slices.Contains(copied, source) {
			t.Errorf("publish-go.yaml does not copy %s", source)
		}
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
