package toolsbundle

import (
	"os"
	"path/filepath"
	"testing"
)

func valid() Bundle {
	return Bundle{
		Version: "0.25.0",
		Token:   "0123456789abcdef0123456789abcdef",
		Scripts: map[string][]byte{"guest-rights.ps1": []byte("r"), "guest-tools.ps1": []byte("t")},
		Files:   map[string][]byte{"guesthouse-guest.exe": []byte("exe")},
		Refresh: map[string][]byte{"idd/take-over-display.ps1": []byte("d")},
	}
}

func TestValidateAcceptsCompleteBundle(t *testing.T) {
	b := valid()
	if err := b.Validate(); err != nil {
		t.Fatal(err)
	}
}

func TestValidateRejectsBadBundles(t *testing.T) {
	cases := map[string]func(*Bundle){
		"version with a command": func(b *Bundle) { b.Version = "0.25.0; calc" },
		"empty token":            func(b *Bundle) { b.Token = "" },
		"token with a newline":   func(b *Bundle) { b.Token += "\n" },
		"missing script":         func(b *Bundle) { delete(b.Scripts, "guest-tools.ps1") },
		"no files":               func(b *Bundle) { b.Files = nil },
		"parent folder":          func(b *Bundle) { b.Files["../server/evil.exe"] = []byte("x") },
		"backslash path":         func(b *Bundle) { b.Files[`..\evil.exe`] = []byte("x") },
		"absolute path":          func(b *Bundle) { b.Refresh["/evil.ps1"] = []byte("x") },
		"script in a folder":     func(b *Bundle) { b.Scripts["a/b.ps1"] = []byte("x") },
	}
	for name, breakIt := range cases {
		b := valid()
		breakIt(&b)
		if b.Validate() == nil {
			t.Errorf("%s was accepted", name)
		}
	}
}

func TestWriteToLaysOutTheStage(t *testing.T) {
	stage := filepath.Join(t.TempDir(), "stage")
	b := valid()
	if err := b.WriteTo(stage); err != nil {
		t.Fatal(err)
	}
	for path, want := range map[string]string{
		"guest-tools.ps1":                   "t",
		"token":                             b.Token,
		"files/guesthouse-guest.exe":        "exe",
		"refresh/idd/take-over-display.ps1": "d",
	} {
		got, err := os.ReadFile(filepath.Join(stage, filepath.FromSlash(path)))
		if err != nil || string(got) != want {
			t.Errorf("%s: got %q, %v", path, got, err)
		}
	}
}
