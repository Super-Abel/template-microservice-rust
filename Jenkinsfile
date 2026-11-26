// Quality pipeline for a project started from this template.
// Point the agent label and the registry at the project before the first deploy.
pipeline {
    agent any

    options {
        timestamps()
        buildDiscarder(logRotator(numToKeepStr: '10', daysToKeepStr: '14'))
        disableConcurrentBuilds()
        timeout(time: 45, unit: 'MINUTES')
        skipDefaultCheckout(true)
    }

    stages {
        stage('Checkout') {
            steps { checkout scm }
        }

        stage('Build') {
            // `--locked` is the gate: a manifest edit that was not committed fails here.
            steps { sh 'cargo build --workspace --all-targets --locked' }
        }

        stage('Lint') {
            steps { sh 'cargo fmt --all --check && cargo clippy --workspace --all-targets --locked -- -D warnings' }
        }

        stage('Architecture') {
            // tests/layering.rs reads every crate manifest and refuses a widened graph.
            steps { sh 'cargo test --workspace --locked --test layering -- --nocapture' }
        }

        stage('Tests') {
            steps { sh 'cargo test --workspace --locked' }
        }

        stage('Coverage gate') {
            // Rule 15: the inner layers carry the invariants, so they carry the floor.
            steps { sh 'cargo llvm-cov --workspace --branch --locked --ignore-filename-regex "/crates/(api|infrastructure)/src|/src/(main|bin)/" --fail-under-lines 90' }
        }

        stage('Secrets') {
            steps { sh 'gitleaks detect --source . --no-git --redact' }
        }

        stage('Image') {
            steps { sh 'docker build -t kit/svc-template:check templates/service' }
        }
    }

    post {
        always {
            sh 'cargo llvm-cov report --lcov --output-path reports/lcov.info || true'
            archiveArtifacts allowEmptyArchive: true, artifacts: 'reports/**'
        }
    }
}
