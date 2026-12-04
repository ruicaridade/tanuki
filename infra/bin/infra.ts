#!/usr/bin/env node
import { App, CliCredentialsStackSynthesizer } from 'aws-cdk-lib';
import { TanukiStack } from '../lib/tanuki-stack';

const app = new App();
new TanukiStack(app, 'Tanuki', {
  env: { account: process.env.CDK_DEFAULT_ACCOUNT, region: process.env.CDK_DEFAULT_REGION },
  synthesizer: new CliCredentialsStackSynthesizer(),
});
app.synth();
