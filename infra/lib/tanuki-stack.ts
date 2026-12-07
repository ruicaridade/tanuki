import { CfnOutput, Duration, RemovalPolicy, Stack, type StackProps } from 'aws-cdk-lib';
import { Repository, TagStatus } from 'aws-cdk-lib/aws-ecr';
import { CfnPodIdentityAssociation } from 'aws-cdk-lib/aws-eks';
import { Effect, ManagedPolicy, PolicyStatement, Role, ServicePrincipal } from 'aws-cdk-lib/aws-iam';
import { BlockPublicAccess, Bucket, BucketEncryption } from 'aws-cdk-lib/aws-s3';
import { Construct } from 'constructs';

const HARNESS_PREFIX = 'tanuki_';

export class TanukiStack extends Stack {
  constructor(scope: Construct, id: string, props?: StackProps) {
    super(scope, id, props);

    const agentCore = `arn:${this.partition}:bedrock-agentcore:${this.region}:${this.account}`;
    const logGroups = `arn:${this.partition}:logs:${this.region}:${this.account}:log-group`;

    const harnessRole = new Role(this, 'HarnessRole', {
      assumedBy: new ServicePrincipal('bedrock-agentcore.amazonaws.com'),
      description: 'Execution role for Tanuki bot harnesses',
    });

    harnessRole.addToPolicy(
      new PolicyStatement({
        actions: ['bedrock:InvokeModel', 'bedrock:InvokeModelWithResponseStream'],
        resources: [`arn:${this.partition}:bedrock:*::foundation-model/*`, `arn:${this.partition}:bedrock:${this.region}:${this.account}:*`],
      }),
    );
    harnessRole.addToPolicy(
      new PolicyStatement({
        actions: [
          'ecr-public:GetAuthorizationToken',
          'sts:GetServiceBearerToken',
          'xray:PutTraceSegments',
          'xray:PutTelemetryRecords',
          'xray:GetSamplingRules',
          'xray:GetSamplingTargets',
          'logs:PutResourcePolicy',
        ],
        resources: ['*'],
      }),
    );
    harnessRole.addToPolicy(
      new PolicyStatement({
        actions: ['logs:CreateLogGroup', 'logs:DescribeLogStreams'],
        resources: [`${logGroups}:/aws/bedrock-agentcore/runtimes/*`],
      }),
    );
    harnessRole.addToPolicy(
      new PolicyStatement({
        actions: ['logs:DescribeLogGroups'],
        resources: [`${logGroups}:*`],
      }),
    );
    harnessRole.addToPolicy(
      new PolicyStatement({
        actions: ['logs:CreateLogStream', 'logs:PutLogEvents'],
        resources: [`${logGroups}:/aws/bedrock-agentcore/runtimes/*:log-stream:*`],
      }),
    );
    harnessRole.addToPolicy(
      new PolicyStatement({
        actions: ['cloudwatch:PutMetricData'],
        resources: ['*'],
        conditions: { StringEquals: { 'cloudwatch:namespace': 'bedrock-agentcore' } },
      }),
    );
    harnessRole.addToPolicy(
      new PolicyStatement({
        actions: ['bedrock-agentcore:GetWorkloadAccessToken', 'bedrock-agentcore:GetWorkloadAccessTokenForJWT'],
        resources: [
          `${agentCore}:workload-identity-directory/default`,
          `${agentCore}:workload-identity-directory/default/workload-identity/harness_${HARNESS_PREFIX}*`,
        ],
      }),
    );
    harnessRole.addToPolicy(
      new PolicyStatement({
        actions: [
          'bedrock-agentcore:StartBrowserSession',
          'bedrock-agentcore:StopBrowserSession',
          'bedrock-agentcore:GetBrowserSession',
          'bedrock-agentcore:ListBrowserSessions',
          'bedrock-agentcore:UpdateBrowserStream',
          'bedrock-agentcore:ConnectBrowserAutomationStream',
          'bedrock-agentcore:ConnectBrowserLiveViewStream',
        ],
        resources: [`arn:${this.partition}:bedrock-agentcore:${this.region}:aws:browser/*`],
      }),
    );
    harnessRole.addToPolicy(
      new PolicyStatement({
        actions: [
          'bedrock-agentcore:StartCodeInterpreterSession',
          'bedrock-agentcore:StopCodeInterpreterSession',
          'bedrock-agentcore:GetCodeInterpreterSession',
          'bedrock-agentcore:ListCodeInterpreterSessions',
          'bedrock-agentcore:InvokeCodeInterpreter',
        ],
        resources: [`arn:${this.partition}:bedrock-agentcore:${this.region}:aws:code-interpreter/*`],
      }),
    );
    harnessRole.addToPolicy(
      new PolicyStatement({
        actions: [
          'bedrock-agentcore:CreateEvent',
          'bedrock-agentcore:DeleteEvent',
          'bedrock-agentcore:GetEvent',
          'bedrock-agentcore:ListEvents',
          'bedrock-agentcore:RetrieveMemoryRecords',
        ],
        resources: [`${agentCore}:memory/${HARNESS_PREFIX}*`],
      }),
    );

    const archive = new Bucket(this, 'ArchiveBucket', {
      blockPublicAccess: BlockPublicAccess.BLOCK_ALL,
      encryption: BucketEncryption.S3_MANAGED,
      enforceSSL: true,
      removalPolicy: RemovalPolicy.RETAIN,
    });

    const skills = new Bucket(this, 'SkillsBucket', {
      blockPublicAccess: BlockPublicAccess.BLOCK_ALL,
      encryption: BucketEncryption.S3_MANAGED,
      enforceSSL: true,
      removalPolicy: RemovalPolicy.RETAIN,
    });

    harnessRole.addToPolicy(
      new PolicyStatement({
        actions: ['s3:GetObject'],
        resources: [skills.arnForObjects('skills/*')],
      }),
    );
    harnessRole.addToPolicy(
      new PolicyStatement({
        actions: ['s3:ListBucket'],
        resources: [skills.bucketArn],
      }),
    );

    const tanukiPolicy = new ManagedPolicy(this, 'TanukiPolicy', {
      description: 'Lets Tanuki manage and invoke its bot harnesses',
      statements: [
        new PolicyStatement({
          actions: [
            'bedrock-agentcore:CreateHarness',
            'bedrock-agentcore:UpdateHarness',
            'bedrock-agentcore:DeleteHarness',
            'bedrock-agentcore:GetHarness',
            'bedrock-agentcore:InvokeHarness',
            'bedrock-agentcore:CreateAgentRuntime',
            'bedrock-agentcore:UpdateAgentRuntime',
            'bedrock-agentcore:DeleteAgentRuntime',
            'bedrock-agentcore:InvokeAgentRuntime',
            'bedrock-agentcore:GetAgentRuntime',
            'bedrock-agentcore:CreateAgentRuntimeEndpoint',
            'bedrock-agentcore:UpdateAgentRuntimeEndpoint',
            'bedrock-agentcore:DeleteAgentRuntimeEndpoint',
            'bedrock-agentcore:GetAgentRuntimeEndpoint',
            'bedrock-agentcore:CreateMemory',
            'bedrock-agentcore:UpdateMemory',
            'bedrock-agentcore:DeleteMemory',
            'bedrock-agentcore:GetMemory',
            'bedrock-agentcore:CreateWorkloadIdentity',
            'bedrock-agentcore:UpdateWorkloadIdentity',
            'bedrock-agentcore:DeleteWorkloadIdentity',
            'bedrock-agentcore:GetWorkloadIdentity',
          ],
          resources: [`${agentCore}:*`],
        }),
        new PolicyStatement({
          actions: ['s3:PutObject'],
          resources: [archive.arnForObjects('events/*')],
        }),
        new PolicyStatement({
          actions: ['s3:PutObject'],
          resources: [skills.arnForObjects('skills/*')],
        }),
        new PolicyStatement({
          actions: ['logs:DeleteLogGroup'],
          resources: [`${logGroups}:/aws/bedrock-agentcore/runtimes/harness_${HARNESS_PREFIX}*`],
        }),
        new PolicyStatement({
          effect: Effect.ALLOW,
          actions: ['iam:PassRole'],
          resources: [harnessRole.roleArn],
          conditions: { StringEquals: { 'iam:PassedToService': 'bedrock-agentcore.amazonaws.com' } },
        }),
      ],
    });

    const tanukiRole = new Role(this, 'TanukiRole', {
      assumedBy: new ServicePrincipal('pods.eks.amazonaws.com').withSessionTags(),
      description: 'Role Tanuki pods assume through EKS Pod Identity',
      managedPolicies: [tanukiPolicy],
    });

    const repository = new Repository(this, 'Repository', {
      repositoryName: 'tanuki',
      imageScanOnPush: true,
      lifecycleRules: [
        { tagStatus: TagStatus.UNTAGGED, maxImageAge: Duration.days(7) },
        { tagStatus: TagStatus.ANY, maxImageCount: 30 },
      ],
    });

    const clusterName: string | undefined = this.node.tryGetContext('clusterName');

    if (clusterName) {
      new CfnPodIdentityAssociation(this, 'PodIdentityAssociation', {
        clusterName,
        namespace: this.node.tryGetContext('namespace') ?? 'tanuki',
        serviceAccount: this.node.tryGetContext('serviceAccount') ?? 'tanuki',
        roleArn: tanukiRole.roleArn,
      });
    }

    new CfnOutput(this, 'HarnessRoleArn', { value: harnessRole.roleArn });
    new CfnOutput(this, 'TanukiPolicyArn', { value: tanukiPolicy.managedPolicyArn });
    new CfnOutput(this, 'TanukiRoleArn', { value: tanukiRole.roleArn });
    new CfnOutput(this, 'RepositoryUri', { value: repository.repositoryUri });
    new CfnOutput(this, 'ArchiveBucketName', { value: archive.bucketName });
    new CfnOutput(this, 'SkillsBucketName', { value: skills.bucketName });
  }
}
