import { CfnOutput, Duration, RemovalPolicy, Stack, type StackProps } from 'aws-cdk-lib';
import { Repository, TagStatus } from 'aws-cdk-lib/aws-ecr';
import { CfnPodIdentityAssociation } from 'aws-cdk-lib/aws-eks';
import { ManagedPolicy, PolicyStatement, Role, ServicePrincipal } from 'aws-cdk-lib/aws-iam';
import { BlockPublicAccess, Bucket, BucketEncryption } from 'aws-cdk-lib/aws-s3';
import { Construct } from 'constructs';

export class TanukiStack extends Stack {
  constructor(scope: Construct, id: string, props?: StackProps) {
    super(scope, id, props);

    const archive = new Bucket(this, 'ArchiveBucket', {
      blockPublicAccess: BlockPublicAccess.BLOCK_ALL,
      encryption: BucketEncryption.S3_MANAGED,
      enforceSSL: true,
      removalPolicy: RemovalPolicy.RETAIN,
    });

    const botRolePath: string = this.node.tryGetContext('botRolePath') ?? '/tanuki-bot/';

    const tanukiPolicy = new ManagedPolicy(this, 'TanukiPolicy', {
      description:
        'Lets Tanuki invoke Bedrock models, run code interpreter and browser sessions, and assume bot roles',
      statements: [
        new PolicyStatement({
          actions: ['bedrock:InvokeModel', 'bedrock:InvokeModelWithResponseStream'],
          resources: [
            `arn:${this.partition}:bedrock:*::foundation-model/*`,
            `arn:${this.partition}:bedrock:*:${this.account}:inference-profile/*`,
          ],
        }),
        new PolicyStatement({
          actions: [
            'bedrock-agentcore:StartCodeInterpreterSession',
            'bedrock-agentcore:StopCodeInterpreterSession',
            'bedrock-agentcore:GetCodeInterpreterSession',
            'bedrock-agentcore:InvokeCodeInterpreter',
          ],
          resources: [`arn:${this.partition}:bedrock-agentcore:${this.region}:aws:code-interpreter/*`],
        }),
        new PolicyStatement({
          actions: [
            'bedrock-agentcore:StartBrowserSession',
            'bedrock-agentcore:StopBrowserSession',
            'bedrock-agentcore:GetBrowserSession',
            'bedrock-agentcore:ConnectBrowserAutomationStream',
          ],
          resources: [`arn:${this.partition}:bedrock-agentcore:${this.region}:aws:browser/*`],
        }),
        new PolicyStatement({
          actions: ['sts:AssumeRole', 'sts:SetSourceIdentity', 'sts:TagSession'],
          resources: [`arn:${this.partition}:iam::${this.account}:role${botRolePath}*`],
        }),
        new PolicyStatement({
          actions: ['s3:PutObject'],
          resources: [archive.arnForObjects('events/*')],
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

    new CfnOutput(this, 'TanukiPolicyArn', { value: tanukiPolicy.managedPolicyArn });
    new CfnOutput(this, 'TanukiRoleArn', { value: tanukiRole.roleArn });
    new CfnOutput(this, 'RepositoryUri', { value: repository.repositoryUri });
    new CfnOutput(this, 'ArchiveBucketName', { value: archive.bucketName });
  }
}
