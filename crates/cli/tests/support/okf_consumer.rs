//! The pinned upstream OKF consumer is external test infrastructure.

use std::{collections::BTreeMap, path::Path, time::Duration};

use serde_json::{json, Value};
use testcontainers_modules::testcontainers::{
    core::{ExecCommand, WaitFor},
    runners::{SyncBuilder, SyncRunner},
    Container, GenericBuildableImage, GenericImage, ImageExt,
};

const SOURCE_SHA256: &str = "2edb22b6796b242f7cc9135b1722a9966052277b2698477b4545148f53990882";

// Transport only: all fixtures, expectations, and assertions live in Rust.
// The upstream methods, including their limitations, are invoked unchanged.
const BRIDGE: &str = r#"
import hashlib, json, platform, signal, sys
from datetime import datetime
from pathlib import Path
import yaml
import document

signal.alarm(30)
request = json.loads(sys.argv[1])
now = datetime.fromisoformat(request['now'])
results = {}
for path, text in request['documents'].items():
    try:
        parsed = document.OKFDocument.parse(text)
        error = None
        try:
            parsed.validate()
        except document.OKFDocumentError as failure:
            error = str(failure)
        roundtrip = None
        roundtrip_error = None
        try:
            roundtrip = document.OKFDocument.parse(parsed.serialize())
        except document.OKFDocumentError as failure:
            roundtrip_error = str(failure)
        results[path] = {
            'frontmatter': parsed.frontmatter,
            'body': parsed.body,
            'roundtrip_frontmatter': roundtrip.frontmatter if roundtrip else None,
            'roundtrip_body': roundtrip.body if roundtrip else None,
            'roundtrip_error': roundtrip_error,
            'validation_error': error,
            'verified': document.normalize_verified(parsed.frontmatter),
            'trust': document.trust_tier(parsed.frontmatter),
            'stale': document.is_stale(parsed.frontmatter, now),
        }
    except document.OKFDocumentError as failure:
        results[path] = {'parse_error': str(failure)}

print(json.dumps({
    'source_sha256': hashlib.sha256(Path(document.__file__).read_bytes()).hexdigest(),
    'python': platform.python_version(),
    'pyyaml': yaml.__version__,
    'documents': results,
}, ensure_ascii=False))
"#;

pub struct OkfConsumer {
    container: Container<GenericImage>,
}

impl OkfConsumer {
    pub fn start() -> Self {
        let image = GenericBuildableImage::new("dbmd-test-okf-consumer", "62432a0-python3.13.7-yaml6.0.3")
            .with_dockerfile_string(include_str!("okf_upstream/Dockerfile"))
            .with_data(include_bytes!("okf_upstream/requirements.txt").to_vec(), "requirements.txt")
            .with_data(include_bytes!("okf_upstream/document.py").to_vec(), "document.py")
            .build_image()
            .expect("pinned OKF consumer image should build; cold provisioning needs Docker registry and PyPI access");
        let container = image
            .with_wait_for(WaitFor::message_on_stdout("okf-consumer-ready"))
            .with_network("none")
            .with_startup_timeout(Duration::from_secs(30))
            .start()
            .expect("isolated upstream OKF consumer should start; Docker must be running");
        Self { container }
    }

    pub fn parse(
        &self,
        documents: &BTreeMap<String, String>,
        now: &str,
    ) -> BTreeMap<String, Value> {
        let payload = json!({ "documents": documents, "now": now }).to_string();
        let mut execution = self
            .container
            .exec(ExecCommand::new(["python", "-c", BRIDGE, &payload]))
            .expect("upstream OKF consumer process should execute");
        let stdout = execution
            .stdout_to_vec()
            .expect("consumer stdout should be readable");
        let stderr = execution
            .stderr_to_vec()
            .expect("consumer stderr should be readable");
        assert_eq!(
            execution
                .exit_code()
                .expect("consumer exit status should be available"),
            Some(0),
            "{}",
            String::from_utf8(stderr).expect("consumer errors should be UTF-8")
        );
        let response: Value =
            serde_json::from_slice(&stdout).expect("consumer response should be JSON");
        assert_eq!(response["source_sha256"], SOURCE_SHA256);
        assert_eq!(response["python"], "3.13.7");
        assert_eq!(response["pyyaml"], "6.0.3");
        serde_json::from_value(response["documents"].clone())
            .expect("consumer document map should be structured")
    }
}

pub fn bundle_documents(root: &Path) -> BTreeMap<String, String> {
    fn visit(root: &Path, directory: &Path, documents: &mut BTreeMap<String, String>) {
        for entry in std::fs::read_dir(directory).expect("bundle directory should be readable") {
            let path = entry.expect("bundle entry should be readable").path();
            if path.is_dir() {
                visit(root, &path, documents);
            } else if path.extension().is_some_and(|extension| extension == "md") {
                let relative = path
                    .strip_prefix(root)
                    .expect("bundle entry stays below root");
                let relative = relative
                    .to_str()
                    .expect("bundle paths should be UTF-8")
                    .replace('\\', "/");
                let text =
                    std::fs::read_to_string(&path).expect("OKF output should be valid UTF-8");
                assert!(
                    documents.insert(relative, text).is_none(),
                    "bundle paths must be unique"
                );
            }
        }
    }

    let mut documents = BTreeMap::new();
    visit(root, root, &mut documents);
    documents
}
